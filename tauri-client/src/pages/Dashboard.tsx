import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import { useRemoteControl } from "../hooks/useRemoteControl";
import "./Dashboard.css";

interface CliConfig { name: string; executable: string; args: string[]; }
interface SessionInfo { id: string; cli_type: string; status: string; working_dir: string; created_at: string; exit_code: number | null; }
interface PermissionMode { id: string; label: string; description: string; args: string[]; }

const CLI_LABELS: Record<string, string> = { claude: "Claude Code", codex: "Codex CLI", gemini: "Gemini CLI", shell: "Local Shell" };
const CLI_ICONS: Record<string, string> = { claude: "🧠", codex: "💻", gemini: "💎", shell: "⬛" };

export default function Dashboard() {
  const navigate = useNavigate();
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [permModes, setPermModes] = useState<PermissionMode[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [showModal, setShowModal] = useState(false);

  const [selectedCli, setSelectedCli] = useState("claude");
  const [selectedPermMode, setSelectedPermMode] = useState("default");
  const [workingDir, setWorkingDir] = useState("");

  const [hasRemote, setHasRemote] = useState(false);
  useEffect(() => {(async()=>{
    try { const t=await invoke<string|null>("get_token"); const u=await invoke<string|null>("get_server_url"); setHasRemote(!!(t&&u)); } catch {}
  })()},[]);

  const loadConfigs = useCallback(async () => { try { setCliConfigs(await invoke<CliConfig[]>("get_cli_configs")); } catch {} }, []);
  const loadHistory = useCallback(async () => { try { const h=await invoke<string[]>("get_dir_history"); setDirHistory(h); if(h.length) setWorkingDir(h[0]); } catch {} }, []);
  const loadPerms = useCallback(async (t:string) => { try { setPermModes(await invoke<PermissionMode[]>("get_permission_modes",{cliType:t})); setSelectedPermMode("default"); } catch {} }, []);
  const refresh = useCallback(async () => { try { setSessions(await invoke<SessionInfo[]>("list_sessions")); } catch {} }, []);

  useEffect(() => { loadConfigs(); loadHistory(); refresh(); const i=setInterval(refresh,3000); return ()=>clearInterval(i); }, [loadConfigs,loadHistory,refresh]);
  useEffect(() => { loadPerms(selectedCli); }, [selectedCli,loadPerms]);

  const openModal = () => { setShowModal(true); setError(""); };
  const handlePickDir = async () => { try { const p=await invoke<string|null>("pick_directory"); if(p){ setWorkingDir(p); await invoke("add_dir_history",{dir:p}); setDirHistory(await invoke<string[]>("get_dir_history")); } } catch {} };

  const handleCreate = async () => {
    if(!workingDir.trim()){ setError("请选择工作目录"); return; }
    setError(""); setLoading(true);
    try {
      const mode = permModes.find(m=>m.id===selectedPermMode);
      const sid = await invoke<string>("create_session",{cliType:selectedCli,workingDir,cols:80,rows:24,extraArgs:mode?.args??[]});
      await invoke("add_dir_history",{dir:workingDir});
      await refresh();
      setShowModal(false);
      navigate(`/session/${sid}`);
    } catch(e){ setError(String(e)); } finally { setLoading(false); }
  };

  const handleKill = async (sid:string) => { try { await invoke("kill_session",{sessionId:sid}); await refresh(); } catch {} };

  return (
    <div className="dash">
      {/* ====== 左侧边栏 ====== */}
      <aside className="side">
        <div className="side-top">
          <h1 className="logo">⚡ CLI Remote</h1>
          <span className={`badge ${remote.isConnected?"on":"off"}`}>
            {remote.isConnected?"🟢 远程":"🏠 离线"}
          </span>
        </div>

        <button className="btn-add" onClick={openModal}>
          <span className="add-icon">+</span> 新建会话
        </button>

        <nav className="sess-list">
          {sessions.length===0 && <div className="empty">暂无会话</div>}
          {sessions.map(s=>(
            <div key={s.id} className={`sess-item ${s.status}`} onClick={()=>navigate(`/session/${s.id}`)}>
              <span className="sess-icon">{CLI_ICONS[s.cli_type]||"❓"}</span>
              <div className="sess-body">
                <span className="sess-name">{CLI_LABELS[s.cli_type]||s.cli_type}</span>
                <span className="sess-path">{s.working_dir.split("\\").pop()||s.working_dir}</span>
              </div>
              <button className="sess-kill" onClick={e=>{e.stopPropagation();handleKill(s.id);}}>⏻</button>
            </div>
          ))}
        </nav>

        <div className="side-bot">
          {hasRemote ? (
            <button onClick={remote.isConnected?remote.disconnect:remote.connect}
              className={`btn-connect ${remote.isConnected?"on":""}`}>
              {remote.isConnected?"断开远程":"连接远程"}
            </button>
          ) : (
            <button onClick={()=>navigate("/login")} className="btn-connect">配置远程</button>
          )}
        </div>
      </aside>

      {/* ====== 右侧主区 ====== */}
      <main className="main">
        <div className="hero">
          <h2>选择 CLI 快速开始</h2>
          <div className="cards">
            {cliConfigs.map(cfg=>{
              const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
              return (
                <button key={k} className="card" onClick={()=>{setSelectedCli(k);openModal();}}>
                  <span className="card-icon">{CLI_ICONS[k]}</span>
                  <span className="card-name">{CLI_LABELS[k]}</span>
                  <span className="card-desc">{k==="claude"?"Anthropic AI 编程助手":k==="codex"?"OpenAI 命令行工具":k==="gemini"?"Google AI 编程助手":"系统命令行"}</span>
                </button>
              );
            })}
          </div>
        </div>
      </main>

      {/* ====== 新建会话弹窗 ====== */}
      {showModal && (
        <div className="modal-overlay" onClick={()=>setShowModal(false)}>
          <div className="modal" onClick={e=>e.stopPropagation()}>
            <div className="modal-head">
              <h3>新建会话</h3>
              <button className="modal-close" onClick={()=>setShowModal(false)}>✕</button>
            </div>
            <div className="modal-body">
              <div className="field">
                <label>CLI 类型</label>
                <select value={selectedCli} onChange={e=>setSelectedCli(e.target.value)}>
                  {cliConfigs.map(cfg=>{
                    const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
                    return <option key={k} value={k}>{CLI_ICONS[k]} {CLI_LABELS[k]}</option>;
                  })}
                </select>
              </div>

              {(selectedCli==="claude"||selectedCli==="codex") && permModes.length>0 && (
                <div className="field">
                  <label>权限模式</label>
                  <div className="perm-opts">
                    {permModes.map(m=>(
                      <label key={m.id} className={`perm-opt ${selectedPermMode===m.id?"sel":""}`}>
                        <input type="radio" name="perm" value={m.id} checked={selectedPermMode===m.id} onChange={()=>setSelectedPermMode(m.id)} />
                        <div>
                          <span className="perm-label">{m.label}</span>
                          <span className="perm-desc">{m.description}</span>
                        </div>
                      </label>
                    ))}
                  </div>
                </div>
              )}

              <div className="field">
                <label>工作目录</label>
                <div className="dir-row">
                  <input value={workingDir} onChange={e=>setWorkingDir(e.target.value)} placeholder="选择目录..." list="dirs" />
                  <datalist id="dirs">{dirHistory.map(d=><option key={d} value={d} />)}</datalist>
                  <button onClick={handlePickDir} className="btn-browse-sm">浏览</button>
                </div>
                {dirHistory.length>0 && (
                  <div className="dir-chips">
                    {dirHistory.slice(0,5).map(d=>(
                      <button key={d} onClick={()=>setWorkingDir(d)} className="chip">{d.split("\\").pop()||d}</button>
                    ))}
                  </div>
                )}
              </div>

              {error && <div className="err">{error}</div>}
            </div>
            <div className="modal-foot">
              <button onClick={()=>setShowModal(false)} className="btn-cancel">取消</button>
              <button onClick={handleCreate} disabled={loading||!workingDir.trim()} className="btn-confirm">
                {loading?"创建中...":"启动"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
