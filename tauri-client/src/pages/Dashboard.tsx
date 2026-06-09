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
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [selectedCli, setSelectedCli] = useState("shell");
  const [workingDir, setWorkingDir] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const navigate = useNavigate();
  const remote = useRemoteControl();
  const [showQR, setShowQR] = useState(false);

  // 加载 CLI 配置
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
    } catch (e) {
      console.error("Failed to list sessions:", e);
    }
  }, []);

  useEffect(() => {
    loadConfigs();
    refreshSessions();
    const interval = setInterval(refreshSessions, 3000);
    return () => clearInterval(interval);
  }, [loadConfigs, refreshSessions]);

  // 创建会话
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

  // 终止会话
  const handleKillSession = async (sessionId: string) => {
    try {
      await invoke("kill_session", { sessionId });
      await refreshSessions();
    } catch (e) {
      console.error("Failed to kill session:", e);
    }
  };

  // 进入终端
  const handleOpenTerminal = (sessionId: string) => {
    navigate(`/session/${sessionId}`);
  };

  return (
    <div className="dashboard-page">
      <header className="dashboard-header">
        <h1>CLI Remote Manager</h1>
        <div className="header-info">
          <span className={`remote-status status-${remote.status.toLowerCase()}`}>
            {remote.status === "Connected" ? "🟢 已连接" :
             remote.status === "Connecting" ? "🟡 连接中" :
             remote.status === "Reconnecting" ? "🟠 重连中" : "⚫ 未连接"}
          </span>
          {!remote.isConnected ? (
            <button
              className="btn-connect"
              onClick={remote.connect}
              disabled={remote.loading}
            >
              {remote.loading ? "..." : "连接服务器"}
            </button>
          ) : (
            <button className="btn-disconnect" onClick={remote.disconnect}>
              断开
            </button>
          )}
          <button className="btn-qr" onClick={() => setShowQR(true)}>
            📱 绑定
          </button>
          <span className="session-count">
            {sessions.length} 个活跃会话
          </span>
        </div>
      </header>

      <div className="dashboard-content">
        {/* 创建会话区域 */}
        <section className="create-section">
          <h2>创建新会话</h2>
          <div className="create-form">
            <div className="form-row">
              <select
                value={selectedCli}
                onChange={(e) => setSelectedCli(e.target.value)}
              >
                {cliConfigs.map((cfg) => (
                  <option key={cfg.executable} value={cfg.executable === "cmd.exe" || cfg.executable === "/bin/sh" ? "shell" : cfg.executable}>
                    {cfg.name}
                  </option>
                ))}
              </select>
              <input
                type="text"
                value={workingDir}
                onChange={(e) => setWorkingDir(e.target.value)}
                placeholder="工作目录（留空使用默认）"
              />
              <button
                onClick={handleCreateSession}
                disabled={loading}
                className="btn-create"
              >
                {loading ? "创建中..." : "+ 创建会话"}
              </button>
            </div>
            {error && <div className="error-msg">{error}</div>}
          </div>
        </section>

        {/* 会话列表区域 */}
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
