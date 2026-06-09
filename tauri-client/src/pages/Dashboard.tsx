import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { useRemoteControl } from "../hooks/useRemoteControl";
import "@xterm/xterm/css/xterm.css";
import "./Dashboard.css";

interface CliConfig { name: string; executable: string; args: string[]; }
interface SessionInfo { id: string; name: string; cli_type: string; status: string; working_dir: string; created_at: string; exit_code: number | null; }
interface DirSession { id: string; modified: string; summary: string; }
interface PermMode { id: string; label: string; description: string; args: string[]; }

const CLI_LABELS: Record<string, string> = { claude: "Claude Code", codex: "Codex CLI", gemini: "Gemini CLI", shell: "Local Shell" };
const CLI_ICONS: Record<string, string> = { claude: "🧠", codex: "💻", gemini: "💎", shell: "⬛" };

export default function Dashboard() {
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [permModes, setPermModes] = useState<PermMode[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [showCreate, setShowCreate] = useState(false);
  const [showLogin, setShowLogin] = useState(false);

  const [selectedCli, setSelectedCli] = useState("claude");
  const [selectedPerm, setSelectedPerm] = useState("default");
  const [workingDir, setWorkingDir] = useState("");
  const [activeId, setActiveId] = useState<string | null>(null);

  const [hasRemote, setHasRemote] = useState(false);
  const [loginForm, setLoginForm] = useState({ server: "https://localhost:3000", user: "", pass: "" });
  const [loginErr, setLoginErr] = useState("");
  const [isRegister, setIsRegister] = useState(false);
  const [sessionName, setSessionName] = useState("");
  const [dirSessions, setDirSessions] = useState<DirSession[]>([]);
  const [renameId, setRenameId] = useState<string | null>(null);
  const [renameName, setRenameName] = useState("");
  const [showHistory, setShowHistory] = useState(false);
  const [histDirSessions, setHistDirSessions] = useState<DirSession[]>([]);
  const [histDir, setHistDir] = useState("");

  // Term refs
  const termRef = useRef<Terminal | null>(null);
  const termContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => { (async () => { try { const t=await invoke<string|null>("get_token"); const u=await invoke<string|null>("get_server_url"); setHasRemote(!!(t&&u)); } catch{} })(); }, []);

  const loadConfigs = useCallback(async () => { try { setCliConfigs(await invoke<CliConfig[]>("get_cli_configs")); } catch {} }, []);
  const loadHistory = useCallback(async () => { try { const h=await invoke<string[]>("get_dir_history"); setDirHistory(h); if(h.length) setWorkingDir(h[0]); } catch {} }, []);
  const loadPerms = useCallback(async (t:string) => { try { setPermModes(await invoke<PermMode[]>("get_permission_modes",{cliType:t})); setSelectedPerm("default"); } catch {} }, []);
  const refresh = useCallback(async () => { try { setSessions(await invoke<SessionInfo[]>("list_sessions")); } catch {} }, []);

  useEffect(() => { loadConfigs(); loadHistory(); refresh(); const i=setInterval(refresh,3000); return ()=>clearInterval(i); }, [loadConfigs,loadHistory,refresh]);
  const loadDirSessions = useCallback(async (dir:string) => { try { setDirSessions(await invoke<DirSession[]>("list_directory_sessions",{directory:dir})); } catch {} }, []);
  useEffect(() => { loadPerms(selectedCli); }, [selectedCli,loadPerms]);
  useEffect(() => { if(workingDir) loadDirSessions(workingDir); }, [workingDir,loadDirSessions]);

  // Terminal lifecycle
  useEffect(() => {
    if (!activeId || !termContainerRef.current) return;
    const term = new Terminal({ cursorBlink:true, fontSize:14, fontFamily:'Menlo,"Cascadia Code",monospace', theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"}, scrollback:10000, convertEol:true });
    const fit = new FitAddon(); term.loadAddon(fit); try{term.loadAddon(new WebglAddon());}catch{}
    term.open(termContainerRef.current); fit.fit(); term.focus();
    term.writeln("\x1b[1;32m\x1b[0m");

    term.onData(d=>{ invoke("send_input",{sessionId:activeId,data:d}).catch(()=>{}); });
    const obs = new ResizeObserver(()=>{ fit.fit(); invoke("resize_session",{sessionId:activeId,cols:term.cols,rows:term.rows}).catch(()=>{}); });
    obs.observe(termContainerRef.current);

    let unlisten: (()=>void)|undefined;
    listen<string>(`pty:data:${activeId}`,e=>{ try{const bin=atob(e.payload);const bytes=new Uint8Array(bin.length);for(let i=0;i<bin.length;i++)bytes[i]=bin.charCodeAt(i);term.write(bytes);}catch{} }).then(f=>{unlisten=f;});
    listen<number>(`pty:exit:${activeId}`,_=>{ term.writeln("\n\x1b[90m[进程已退出]\x1b[0m"); });

    termRef.current = term;
    return () => { unlisten?.(); obs.disconnect(); term.dispose(); };
  }, [activeId]);

  const handlePickDir = async () => { try { const p=await invoke<string|null>("pick_directory"); if(p){ setWorkingDir(p); await invoke("add_dir_history",{dir:p}); setDirHistory(await invoke<string[]>("get_dir_history")); } } catch {} };

  const handleCreate = async () => {
    if(!workingDir.trim()){ setError("请选择工作目录"); return; }
    setError(""); setLoading(true);
    try {
      const mode = permModes.find(m=>m.id===selectedPerm);
      const sid = await invoke<string>("create_session",{cliType:selectedCli,workingDir,cols:80,rows:24,extraArgs:mode?.args??[],sessionName:sessionName||null});
      await invoke("add_dir_history",{dir:workingDir});
      await refresh();
      setShowCreate(false);
      setActiveId(sid);
    } catch(e){ setError(String(e)); } finally { setLoading(false); }
  };

  const handleKill = async (sid:string) => { try { await invoke("kill_session",{sessionId:sid}); await refresh(); if(activeId===sid) setActiveId(null); } catch {} };
  const handleRemove = async (sid:string) => { try { await invoke("remove_session",{sessionId:sid}); await refresh(); if(activeId===sid) setActiveId(null); } catch {} };
  const handleReconnect = async (s:SessionInfo) => { setSelectedCli(s.cli_type); setWorkingDir(s.working_dir); setShowCreate(true); };
  const handleRename = async (sid:string) => { try { await invoke("rename_session",{sessionId:sid,newName:renameName}); setRenameId(null); await refresh(); } catch {} };

  const handleLogin = async () => {
    setLoginErr("");
    try {
      const ep = isRegister?"/api/auth/register":"/api/auth/login";
      const resp = await fetch(`${loginForm.server}${ep}`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({username:loginForm.user,password:loginForm.pass})});
      const data = await resp.json();
      if(!resp.ok){ setLoginErr(data.message||"请求失败"); return; }
      await invoke("save_token",{token:data.token});
      await invoke("save_server_url",{url:loginForm.server});
      setHasRemote(true);
      setShowLogin(false);
    } catch { setLoginErr("无法连接服务器"); }
  };

  const activeSession = sessions.find(s=>s.id===activeId);

  return (
    <div className="dash">
      {/* ====== 左侧边栏 ====== */}
      <aside className="side">
        <div className="side-top">
          <h1 className="logo">⚡ CLI Remote</h1>
          <span className={`badge ${remote.isConnected?"on":"off"}`}>{remote.isConnected?"🟢 远程":"🏠 离线"}</span>
        </div>

        <button className="btn-add" onClick={()=>setShowCreate(true)}><span className="add-icon">+</span> 新建会话</button>

        <nav className="sess-list">
          {sessions.length===0 && <div className="empty">暂无会话</div>}
          {sessions.map(s=>{
            const isExited = s.status==="exited"||s.status==="killed";
            return (
            <div key={s.id} className={`sess-item ${s.id===activeId?"active":""} ${s.status}`}
              onClick={()=> isExited ? handleReconnect(s) : setActiveId(s.id)}>
              <span className="sess-icon">{isExited?"⏹":CLI_ICONS[s.cli_type]||"❓"}</span>
              <div className="sess-body">
                {renameId===s.id ? (
                  <input className="rename-inp" value={renameName} onChange={e=>setRenameName(e.target.value)}
                    onBlur={()=>handleRename(s.id)} onKeyDown={e=>{if(e.key==="Enter") handleRename(s.id);}}
                    onClick={e=>e.stopPropagation()} autoFocus />
                ) : (
                  <span className="sess-name" onDoubleClick={e=>{e.stopPropagation();setRenameId(s.id);setRenameName(s.name||s.cli_type);}}>
                    {s.name||CLI_LABELS[s.cli_type]||s.cli_type}
                  </span>
                )}
                <span className="sess-path">{isExited ? "已断开 — 点击重连" : s.working_dir.split("\\").pop()||s.working_dir}</span>
              </div>
              {isExited ? (
                <button className="sess-remove" onClick={e=>{e.stopPropagation();handleRemove(s.id);}} title="移除">✕</button>
              ) : (
                <button className="sess-kill" onClick={e=>{e.stopPropagation();handleKill(s.id);}}>⏻</button>
              )}
            </div>
          )})}
        </nav>

        {/* 历史会话折叠面板 */}
        <div className="hist-panel">
          <button className="hist-toggle" onClick={()=>{
            setShowHistory(!showHistory);
            if (!showHistory && workingDir) {
              setHistDir(workingDir);
              invoke<DirSession[]>("list_directory_sessions",{directory:workingDir}).then(setHistDirSessions).catch(()=>{});
            }
          }}>
            📂 历史会话 {histDirSessions.length>0 ? `(${histDirSessions.length})` : ''}
            <span className={`hist-arrow ${showHistory?"open":""}`}>▸</span>
          </button>
          {showHistory && (
            <div className="hist-list">
              <div className="hist-dir-row">
                <input value={histDir} onChange={e=>setHistDir(e.target.value)} placeholder="目录路径" className="hist-dir-inp" />
                <button onClick={()=>{invoke<DirSession[]>("list_directory_sessions",{directory:histDir}).then(setHistDirSessions).catch(()=>{});}} className="hist-refresh">🔄</button>
              </div>
              {histDirSessions.length===0 && <div className="hist-empty">无历史记录</div>}
              {histDirSessions.map(ds=>(
                <div key={ds.id} className="hist-item" onClick={async()=>{
                  const sid = await invoke<string>("create_session",{cliType:"claude",workingDir:histDir,cols:80,rows:24,extraArgs:["--resume",ds.id],sessionName:`Resume ${ds.id.slice(0,8)}`});
                  await refresh();
                  setActiveId(sid);
                }}>
                  <span className="hist-time">{ds.modified}</span>
                  <span className="hist-summary">{ds.summary||ds.id.slice(0,16)}</span>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="side-bot">
          {hasRemote ? (
            <button onClick={remote.isConnected?remote.disconnect:remote.connect} className={`btn-connect ${remote.isConnected?"on":""}`}>
              {remote.isConnected?"断开远程":"连接远程"}
            </button>
          ) : (
            <button onClick={()=>setShowLogin(true)} className="btn-connect btn-login">登录远程服务器</button>
          )}
        </div>
      </aside>

      {/* ====== 右侧区域 ====== */}
      <main className="main">
        {activeSession ? (
          <div className="term-panel">
            <div className="term-topbar">
              <span className="term-title">{CLI_LABELS[activeSession.cli_type]} — {activeSession.working_dir.split("\\").pop()}</span>
              <button className="term-kill" onClick={()=>handleKill(activeSession.id)}>⏻ 终止会话</button>
            </div>
            <div className="term-wrap" ref={termContainerRef} />
          </div>
        ) : (
          <div className="hero">
            <h2>选择 CLI 快速开始</h2>
            <div className="cards">
              {cliConfigs.map(cfg=>{
                const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
                return <button key={k} className="card" onClick={()=>{setSelectedCli(k);setShowCreate(true);}}>
                  <span className="card-icon">{CLI_ICONS[k]}</span>
                  <span className="card-name">{CLI_LABELS[k]}</span>
                </button>;
              })}
            </div>
          </div>
        )}
      </main>

      {/* ====== 新建会话弹窗 ====== */}
      {showCreate && (
        <div className="md-overlay" onClick={()=>setShowCreate(false)}>
          <div className="md" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>新建会话</h3><button className="md-close" onClick={()=>setShowCreate(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld">
                <label>CLI 类型</label>
                <select value={selectedCli} onChange={e=>setSelectedCli(e.target.value)}>
                  {cliConfigs.map(cfg=>{ const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
                    return <option key={k} value={k}>{CLI_ICONS[k]} {CLI_LABELS[k]}</option>; })}
                </select>
              </div>
              {(selectedCli==="claude"||selectedCli==="codex") && permModes.length>0 && (
                <div className="fld">
                  <label>权限模式</label>
                  <select value={selectedPerm} onChange={e=>setSelectedPerm(e.target.value)}>
                    {permModes.map(m=><option key={m.id} value={m.id}>{m.label} — {m.description}</option>)}
                  </select>
                </div>
              )}
              <div className="fld">
                <label>会话名称</label>
                <input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder={selectedCli==="claude"?"我的 Claude 会话":"可选"} />
              </div>
              <div className="fld">
                <label>工作目录</label>
                <div className="dir-inp">
                  <input value={workingDir} onChange={e=>setWorkingDir(e.target.value)} placeholder="选择目录..." list="dirs" />
                  <datalist id="dirs">{dirHistory.map(d=><option key={d} value={d} />)}</datalist>
                  <button onClick={handlePickDir} className="btn-browse-sm">浏览</button>
                </div>
                {dirHistory.length>0 && <div className="chips">{dirHistory.slice(0,5).map(d=><button key={d} onClick={()=>setWorkingDir(d)} className="chip">{d.split("\\").pop()||d}</button>)}</div>}
                {dirSessions.length>0 && (
                  <div className="fld">
                    <label>📂 目录历史会话 ({dirSessions.length})</label>
                    <div className="dir-sess-list">
                      {dirSessions.map(ds=>(
                        <button key={ds.id} className="dir-sess-item" onClick={()=>{
                          const resumeName = `Resume ${ds.id.slice(0,8)}`;
                          invoke<string>("create_session",{cliType:selectedCli,workingDir,cols:80,rows:24,extraArgs:["--resume",ds.id],sessionName:resumeName}).then(async sid=>{await refresh();setShowCreate(false);setActiveId(sid);}).catch(e=>setError(String(e)));
                        }}>
                          <span>🕐 {ds.modified}</span>
                          <span className="dir-sess-id">{ds.id.slice(0,12)}...</span>
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </div>
              {error && <div className="err">{error}</div>}
            </div>
            <div className="md-foot">
              <button onClick={()=>setShowCreate(false)} className="btn-cancel">取消</button>
              <button onClick={handleCreate} disabled={loading||!workingDir.trim()} className="btn-confirm">{loading?"创建中...":"启动"}</button>
            </div>
          </div>
        </div>
      )}

      {/* ====== 登录弹窗 ====== */}
      {showLogin && (
        <div className="md-overlay" onClick={()=>setShowLogin(false)}>
          <div className="md md-sm" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>{isRegister?"注册":"登录"}远程服务器</h3><button className="md-close" onClick={()=>setShowLogin(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld"><label>服务器地址</label><input value={loginForm.server} onChange={e=>setLoginForm({...loginForm,server:e.target.value})} placeholder="https://your-server.com" /></div>
              <div className="fld"><label>用户名</label><input value={loginForm.user} onChange={e=>setLoginForm({...loginForm,user:e.target.value})} /></div>
              <div className="fld"><label>密码</label><input type="password" value={loginForm.pass} onChange={e=>setLoginForm({...loginForm,pass:e.target.value})} /></div>
              {loginErr && <div className="err">{loginErr}</div>}
            </div>
            <div className="md-foot">
              <button className="btn-cancel" onClick={()=>{setIsRegister(!isRegister);setLoginErr("");}}>{isRegister?"已有账号？去登录":"没有账号？去注册"}</button>
              <button onClick={handleLogin} className="btn-confirm">{isRegister?"注册":"登录"}</button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
