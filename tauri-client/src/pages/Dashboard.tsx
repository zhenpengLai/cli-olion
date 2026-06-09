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

export default function Dashboard() {
  const navigate = useNavigate();
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [selectedCli, setSelectedCli] = useState("shell");
  const [workingDir, setWorkingDir] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [showQR, setShowQR] = useState(false);

  // 检查是否已配置远程连接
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

  // 加载 CLI 配置 (本地功能,无需登录)
  const loadConfigs = useCallback(async () => {
    try {
      const configs = await invoke<CliConfig[]>("get_cli_configs");
      setCliConfigs(configs);
    } catch (e) {
      console.error("Failed to load CLI configs:", e);
    }
  }, []);

  // 刷新会话列表
  const refreshSessions = useCallback(async () => {
    try {
      const list = await invoke<SessionInfo[]>("list_sessions");
      setSessions(list);
    } catch { /* 离线模式 */ }
  }, []);

  useEffect(() => {
    loadConfigs();
    refreshSessions();
    const interval = setInterval(refreshSessions, 3000);
    return () => clearInterval(interval);
  }, [loadConfigs, refreshSessions]);

  // 创建本地会话 (不需要远程连接)
  const handleCreateSession = async () => {
    setError("");
    setLoading(true);
    try {
      const sessionId = await invoke<string>("create_session", {
        cliType: selectedCli,
        workingDir: workingDir || "",
        cols: 80,
        rows: 24,
      });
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
    } catch (e) {
      console.error("Failed to kill session:", e);
    }
  };

  const handleOpenTerminal = (sessionId: string) => {
    navigate(`/session/${sessionId}`);
  };

  return (
    <div className="dashboard-page">
      <header className="dashboard-header">
        <h1>CLI Remote Manager</h1>
        <div className="header-info">
          {/* 远程连接状态 */}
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
        {/* 创建会话 */}
        <section className="create-section">
          <h2>创建本地会话</h2>
          <div className="create-form">
            <div className="form-row">
              <select value={selectedCli} onChange={(e) => setSelectedCli(e.target.value)}>
                {cliConfigs.map((cfg) => {
                  const key = cfg.executable.includes("cmd") || cfg.executable.includes("sh") ? "shell" :
                    cfg.executable === "claude" ? "claude" :
                    cfg.executable === "codex" ? "codex" :
                    cfg.executable === "gemini" ? "gemini" : cfg.executable;
                  return <option key={key} value={key}>{cfg.name}</option>;
                })}
              </select>
              <input
                type="text"
                value={workingDir}
                onChange={(e) => setWorkingDir(e.target.value)}
                placeholder="工作目录（留空=当前目录）"
              />
              <button onClick={handleCreateSession} disabled={loading} className="btn-create">
                {loading ? "..." : "+ 创建"}
              </button>
            </div>
            {error && <div className="error-msg">{error}</div>}
          </div>
        </section>

        {/* 会话列表 */}
        <section className="sessions-section">
          <h2>
            {hasRemoteConfig && remote.isConnected ? "所有会话 (本地 + 远程)" : "本地会话"}
          </h2>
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
