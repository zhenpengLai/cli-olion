import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import SessionList from "../components/SessionList";
import DeviceQR from "../components/DeviceQR";
import { useRemoteControl } from "../hooks/useRemoteControl";
import "./Dashboard.css";

interface CliConfig {
  name: string;
  executable: string;
  args: string[];
}

interface SessionInfo {
  id: string;
  cli_type: string;
  status: string;
  working_dir: string;
  created_at: string;
  exit_code: number | null;
}

interface PermissionMode {
  id: string;
  label: string;
  description: string;
  args: string[];
}

export default function Dashboard() {
  const navigate = useNavigate();
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [selectedCli, setSelectedCli] = useState("claude");
  const [workingDir, setWorkingDir] = useState("");
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [showQR, setShowQR] = useState(false);
  const [permModes, setPermModes] = useState<PermissionMode[]>([]);
  const [selectedPermMode, setSelectedPermMode] = useState("default");

  // 远程状态
  const [hasRemoteConfig, setHasRemoteConfig] = useState(false);
  useEffect(() => {
    (async () => {
      try {
        const token = await invoke<string | null>("get_token");
        const url = await invoke<string | null>("get_server_url");
        setHasRemoteConfig(!!(token && url));
      } catch { /* 离线模式 */ }
    })();
  }, []);

  // 加载 CLI 配置
  const loadConfigs = useCallback(async () => {
    try {
      const configs = await invoke<CliConfig[]>("get_cli_configs");
      setCliConfigs(configs);
    } catch { /* ignore */ }
  }, []);

  // 加载目录历史
  const loadDirHistory = useCallback(async () => {
    try {
      const history = await invoke<string[]>("get_dir_history");
      setDirHistory(history);
      if (history.length > 0) setWorkingDir(history[0]);
    } catch { /* ignore */ }
  }, []);

  // 加载权限模式
  const loadPermModes = useCallback(async (cliType: string) => {
    try {
      const modes = await invoke<PermissionMode[]>("get_permission_modes", {
        cliType,
      });
      setPermModes(modes);
      setSelectedPermMode("default");
    } catch { /* ignore */ }
  }, []);

  // 刷新会话列表
  const refreshSessions = useCallback(async () => {
    try {
      const list = await invoke<SessionInfo[]>("list_sessions");
      setSessions(list);
    } catch { /* ignore */ }
  }, []);

  useEffect(() => {
    loadConfigs();
    loadDirHistory();
    refreshSessions();
    const interval = setInterval(refreshSessions, 3000);
    return () => clearInterval(interval);
  }, [loadConfigs, loadDirHistory, refreshSessions]);

  // CLI 类型变化时加载对应权限模式
  useEffect(() => {
    loadPermModes(selectedCli);
  }, [selectedCli, loadPermModes]);

  // 打开目录选择框
  const handlePickDir = async () => {
    try {
      const path = await invoke<string | null>("pick_directory");
      if (path) {
        setWorkingDir(path);
        await invoke("add_dir_history", { dir: path });
        // 刷新历史列表
        const history = await invoke<string[]>("get_dir_history");
        setDirHistory(history);
      }
    } catch (e) {
      console.error("Pick directory failed:", e);
    }
  };

  // 创建会话
  const handleCreateSession = async () => {
    if (!workingDir.trim()) {
      setError("请先选择工作目录");
      return;
    }
    setError("");
    setLoading(true);
    try {
      // 获取权限模式的额外参数
      const mode = permModes.find((m) => m.id === selectedPermMode);
      const extraArgs = mode?.args ?? [];

      const sessionId = await invoke<string>("create_session", {
        cliType: selectedCli,
        workingDir: workingDir,
        cols: 80,
        rows: 24,
        extraArgs,
      });

      // 保存到历史
      await invoke("add_dir_history", { dir: workingDir });
      await refreshSessions();
      navigate(`/session/${sessionId}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleKillSession = async (sessionId: string) => {
    try {
      await invoke("kill_session", { sessionId });
      await refreshSessions();
    } catch { /* ignore */ }
  };

  const handleOpenTerminal = (sessionId: string) => {
    navigate(`/session/${sessionId}`);
  };

  // 判断是否为 Claude Code（显示权限选项）
  const showPermModes = selectedCli === "claude" || selectedCli === "codex";

  return (
    <div className="dashboard-page">
      <header className="dashboard-header">
        <h1>CLI Remote Manager</h1>
        <div className="header-info">
          {hasRemoteConfig ? (
            <>
              <span className={`remote-status status-${remote.status.toLowerCase()}`}>
                {remote.isConnected ? "🟢 远端已连接" :
                 remote.status === "Connecting" ? "🟡 连接中" :
                 remote.status === "Reconnecting" ? "🟠 重连中" : "⚫ 未连接"}
              </span>
              {!remote.isConnected ? (
                <button className="btn-connect" onClick={remote.connect} disabled={remote.loading}>
                  {remote.loading ? "..." : "连接"}
                </button>
              ) : (
                <button className="btn-disconnect" onClick={remote.disconnect}>断开</button>
              )}
              <button className="btn-qr" onClick={() => setShowQR(true)}>📱</button>
            </>
          ) : (
            <>
              <span className="remote-status status-disconnected">🏠 离线模式</span>
              <button className="btn-connect" onClick={() => navigate("/login")}>
                配置远程
              </button>
            </>
          )}
          <span className="session-count">{sessions.length} 个会话</span>
        </div>
      </header>

      <div className="dashboard-content">
        {/* ===== 创建会话 ===== */}
        <section className="create-section">
          <h2>创建新会话</h2>
          <div className="create-form">
            {/* 第一行: CLI 类型 + 权限模式 */}
            <div className="form-row">
              <select
                value={selectedCli}
                onChange={(e) => setSelectedCli(e.target.value)}
                className="select-cli"
              >
                {cliConfigs.map((cfg) => {
                  const key = cfg.executable.includes("claude") ? "claude" :
                    cfg.executable.includes("codex") ? "codex" :
                    cfg.executable.includes("gemini") ? "gemini" : "shell";
                  return <option key={key} value={key}>{cfg.name}</option>;
                })}
              </select>

              {showPermModes && permModes.length > 0 && (
                <select
                  value={selectedPermMode}
                  onChange={(e) => setSelectedPermMode(e.target.value)}
                  className="select-perm"
                  title={permModes.find(m => m.id === selectedPermMode)?.description}
                >
                  {permModes.map((m) => (
                    <option key={m.id} value={m.id} title={m.description}>
                      {m.label}
                    </option>
                  ))}
                </select>
              )}
            </div>

            {/* 第二行: 工作目录 */}
            <div className="form-row">
              <div className="dir-picker">
                <input
                  type="text"
                  value={workingDir}
                  onChange={(e) => setWorkingDir(e.target.value)}
                  placeholder="选择工作目录..."
                  list="dir-history"
                  className="input-dir"
                />
                <datalist id="dir-history">
                  {dirHistory.map((d) => (
                    <option key={d} value={d} />
                  ))}
                </datalist>
                <button onClick={handlePickDir} className="btn-browse" type="button">
                  📂 浏览
                </button>
              </div>
              <button
                onClick={handleCreateSession}
                disabled={loading || !workingDir.trim()}
                className="btn-create"
              >
                {loading ? "创建中..." : `启动 ${cliConfigs.find(c => {
                  const k = c.executable.includes("claude") ? "claude" : c.executable.includes("codex") ? "codex" : c.executable.includes("gemini") ? "gemini" : "shell";
                  return k === selectedCli;
                })?.name || selectedCli}`}
              </button>
            </div>

            {error && <div className="error-msg">{error}</div>}

            {/* 权限模式说明 */}
            {showPermModes && permModes.length > 0 && (
              <div className="perm-hint">
                💡 {permModes.find(m => m.id === selectedPermMode)?.description}
              </div>
            )}
          </div>
        </section>

        {/* ===== 历史目录 ===== */}
        {dirHistory.length > 0 && (
          <section className="history-section">
            <h2>最近使用</h2>
            <div className="history-list">
              {dirHistory.slice(0, 5).map((dir) => (
                <button
                  key={dir}
                  className="history-item"
                  onClick={() => setWorkingDir(dir)}
                  title={dir}
                >
                  📁 {dir.length > 50 ? "..." + dir.slice(-47) : dir}
                </button>
              ))}
            </div>
          </section>
        )}

        {/* ===== 会话列表 ===== */}
        <section className="sessions-section">
          <h2>活跃会话</h2>
          <SessionList
            sessions={sessions}
            onOpen={handleOpenTerminal}
            onKill={handleKillSession}
          />
        </section>
      </div>

      {showQR && <DeviceQR onClose={() => setShowQR(false)} />}
    </div>
  );
}
