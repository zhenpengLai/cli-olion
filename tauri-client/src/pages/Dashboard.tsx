import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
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

const CLI_LABELS: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
  gemini: "Gemini CLI",
  shell: "Local Shell",
};

export default function Dashboard() {
  const navigate = useNavigate();
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [permModes, setPermModes] = useState<PermissionMode[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [showQR, setShowQR] = useState(false);
  const [showCreate, setShowCreate] = useState(false);

  // 创建表单状态
  const [selectedCli, setSelectedCli] = useState("claude");
  const [selectedPermMode, setSelectedPermMode] = useState("default");
  const [workingDir, setWorkingDir] = useState("");
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);

  const [hasRemoteConfig, setHasRemoteConfig] = useState(false);
  useEffect(() => {
    (async () => {
      try {
        const token = await invoke<string | null>("get_token");
        const url = await invoke<string | null>("get_server_url");
        setHasRemoteConfig(!!(token && url));
      } catch { /* offline */ }
    })();
  }, []);

  const loadConfigs = useCallback(async () => {
    try { setCliConfigs(await invoke<CliConfig[]>("get_cli_configs")); } catch { /* */ }
  }, []);

  const loadDirHistory = useCallback(async () => {
    try {
      const h = await invoke<string[]>("get_dir_history");
      setDirHistory(h);
      if (h.length > 0) setWorkingDir(h[0]);
    } catch { /* */ }
  }, []);

  const loadPermModes = useCallback(async (cliType: string) => {
    try {
      setPermModes(await invoke<PermissionMode[]>("get_permission_modes", { cliType }));
      setSelectedPermMode("default");
    } catch { /* */ }
  }, []);

  const refreshSessions = useCallback(async () => {
    try { setSessions(await invoke<SessionInfo[]>("list_sessions")); } catch { /* */ }
  }, []);

  useEffect(() => { loadConfigs(); loadDirHistory(); refreshSessions();
    const i = setInterval(refreshSessions, 3000); return () => clearInterval(i);
  }, [loadConfigs, loadDirHistory, refreshSessions]);

  useEffect(() => { loadPermModes(selectedCli); }, [selectedCli, loadPermModes]);

  const handlePickDir = async () => {
    try {
      const p = await invoke<string | null>("pick_directory");
      if (p) { setWorkingDir(p); await invoke("add_dir_history", { dir: p });
        setDirHistory(await invoke<string[]>("get_dir_history")); }
    } catch { /* */ }
  };

  const handleCreateSession = async () => {
    if (!workingDir.trim()) { setError("请选择工作目录"); return; }
    setError(""); setLoading(true);
    try {
      const mode = permModes.find(m => m.id === selectedPermMode);
      const sid = await invoke<string>("create_session", {
        cliType: selectedCli, workingDir, cols: 80, rows: 24,
        extraArgs: mode?.args ?? [],
      });
      await invoke("add_dir_history", { dir: workingDir });
      await refreshSessions();
      setShowCreate(false);
      navigate(`/session/${sid}`);
    } catch (e) { setError(String(e)); } finally { setLoading(false); }
  };

  const handleKill = async (sid: string) => {
    try { await invoke("kill_session", { sessionId: sid }); await refreshSessions(); } catch { /* */ }
  };

  const handleOpen = (sid: string) => { setActiveSessionId(sid); navigate(`/session/${sid}`); };

  return (
    <div className="dashboard-layout">
      {/* ====== 左侧边栏 ====== */}
      <aside className="sidebar">
        <div className="sidebar-header">
          <h1 className="logo">CLI Remote</h1>
          <div className="sidebar-status">
            <span className={`dot ${remote.isConnected ? "on" : "off"}`} />
            <span className="status-text">
              {remote.isConnected ? "已连接" : hasRemoteConfig ? "未连接" : "离线"}
            </span>
          </div>
        </div>

        {/* 新建会话按钮 */}
        <div className="sidebar-create">
          <button
            className={`btn-new-session ${showCreate ? "active" : ""}`}
            onClick={() => setShowCreate(!showCreate)}
          >
            <span className="plus-icon">{showCreate ? "−" : "+"}</span>
            新建会话
          </button>

          {showCreate && (
            <div className="create-panel">
              <select value={selectedCli} onChange={e => setSelectedCli(e.target.value)}>
                {cliConfigs.map(cfg => {
                  const k = cfg.executable.includes("claude") ? "claude" :
                    cfg.executable.includes("codex") ? "codex" :
                    cfg.executable.includes("gemini") ? "gemini" : "shell";
                  return <option key={k} value={k}>{CLI_LABELS[k] || cfg.name}</option>;
                })}
              </select>

              {(selectedCli === "claude" || selectedCli === "codex") && permModes.length > 0 && (
                <select value={selectedPermMode} onChange={e => setSelectedPermMode(e.target.value)}>
                  {permModes.map(m => <option key={m.id} value={m.id} title={m.description}>{m.label}</option>)}
                </select>
              )}

              <div className="dir-row">
                <input value={workingDir} onChange={e => setWorkingDir(e.target.value)}
                  placeholder="工作目录" list="dirs" />
                <datalist id="dirs">{dirHistory.map(d => <option key={d} value={d} />)}</datalist>
                <button onClick={handlePickDir} className="btn-browse">📂</button>
              </div>

              {dirHistory.length > 0 && (
                <div className="dir-history">
                  {dirHistory.slice(0, 4).map(d => (
                    <button key={d} onClick={() => setWorkingDir(d)} title={d} className="dir-chip">
                      {d.split("\\").pop() || d}
                    </button>
                  ))}
                </div>
              )}

              {error && <div className="error-msg">{error}</div>}
              <button onClick={handleCreateSession} disabled={loading || !workingDir.trim()}
                className="btn-create">
                {loading ? "创建中..." : "启动"}
              </button>
            </div>
          )}
        </div>

        {/* 会话列表 */}
        <nav className="session-nav">
          <div className="nav-title">会话 ({sessions.length})</div>
          {sessions.length === 0 && <div className="nav-empty">暂无会话</div>}
          {sessions.map(s => (
            <div key={s.id}
              className={`session-item ${s.id === activeSessionId ? "active" : ""} status-${s.status}`}
              onClick={() => handleOpen(s.id)}
            >
              <span className="session-dot" />
              <div className="session-info">
                <span className="session-name">{CLI_LABELS[s.cli_type] || s.cli_type}</span>
                <span className="session-dir">{s.working_dir.split("\\").pop() || s.working_dir}</span>
              </div>
              <button className="btn-close" onClick={e => { e.stopPropagation(); handleKill(s.id); }}
                title="关闭">×</button>
            </div>
          ))}
        </nav>

        {/* 底部工具栏 */}
        <div className="sidebar-footer">
          {hasRemoteConfig ? (
            <button onClick={remote.isConnected ? remote.disconnect : remote.connect}
              className={`btn-remote ${remote.isConnected ? "connected" : ""}`}>
              {remote.isConnected ? "断开远程" : "连接远程"}
            </button>
          ) : (
            <button onClick={() => navigate("/login")} className="btn-remote">配置远程</button>
          )}
          <button onClick={() => setShowQR(true)} className="btn-qr-small" title="绑定设备">📱</button>
        </div>
      </aside>

      {/* ====== 右侧主区域 ====== */}
      <main className="main-area">
        <div className="welcome">
          <h2>CLI Remote Manager</h2>
          <p>选择一个会话开始，或点击 + 创建新会话</p>
          <div className="shortcuts">
            {cliConfigs.slice(0, 4).map(cfg => {
              const k = cfg.executable.includes("claude") ? "claude" :
                cfg.executable.includes("codex") ? "codex" :
                cfg.executable.includes("gemini") ? "gemini" : "shell";
              return (
                <button key={k} className="shortcut-card"
                  onClick={() => { setSelectedCli(k); setShowCreate(true); }}>
                  <span className="card-icon">
                    {k === "claude" ? "🧠" : k === "codex" ? "💻" : k === "gemini" ? "💎" : "⬛"}
                  </span>
                  <span className="card-label">{CLI_LABELS[k]}</span>
                </button>
              );
            })}
          </div>
        </div>
      </main>

      {showQR && <DeviceQR onClose={() => setShowQR(false)} />}
    </div>
  );
}
