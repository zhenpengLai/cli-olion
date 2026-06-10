import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { WebglAddon } from "@xterm/addon-webgl";
import { useRemoteControl } from "../hooks/useRemoteControl";
import "@xterm/xterm/css/xterm.css";
import "./Dashboard.css";

interface CliConfig { name: string; executable: string; args: string[]; }
interface SessionInfo { id: string; name: string; cli_type: string; status: string; working_dir: string; created_at: string; exit_code: number | null; }
function runtime(s: SessionInfo): string {
  try { const start = new Date(s.created_at).getTime();
    const end = (s.status==="exited"||s.status==="killed") ? Date.now() : Date.now();
    const ms = end - start;
    const m = Math.floor(ms/60000); if (m<1) return "刚刚";
    if (m<60) return `${m}分钟`;
    const h = Math.floor(m/60); return `${h}h${m%60}m`; } catch { return ""; } }
function statusText(s: SessionInfo): string {
  if (s.status==="running") return `● 运行中 · ${runtime(s)}`;
  if (s.status==="exited"||s.status==="killed") return `○ ${runtime(s)}`;
  return s.status; }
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
  const [showCreate, setShowCreate] = useState<false | {cliType?: string; workingDir?: string}>(false);
  const [showLogin, setShowLogin] = useState(false);
  const [showHistoryModal, setShowHistoryModal] = useState(false);
  const [historyModalDir, setHistoryModalDir] = useState("");
  const [historyModalSessions, setHistoryModalSessions] = useState<DirSession[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedCli, setSelectedCli] = useState("claude");
  const [selectedPerm, setSelectedPerm] = useState("default");
  const [workingDir, setWorkingDir] = useState("");
  const [sessionName, setSessionName] = useState("");
  const [renameId, setRenameId] = useState<string | null>(null);
  const [renameName, setRenameName] = useState("");

  // 文件夹展开状态
  const [expandedDirs, setExpandedDirs] = useState<Record<string, DirSession[]>>({});

  const [hasRemote, setHasRemote] = useState(false);
  const [loginForm, setLoginForm] = useState({ server: "https://localhost:3000", user: "", pass: "" });
  const [loginErr, setLoginErr] = useState("");
  const [deviceId, setDeviceId] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [editDeviceName, setEditDeviceName] = useState(false);
  const [deviceNameInput, setDeviceNameInput] = useState("");
  const [username, setUsername] = useState("");
  const [isRegister, setIsRegister] = useState(false);

  const termRef = useRef<Terminal | null>(null);
  const termContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => { (async () => { try { const t=await invoke<string|null>("get_token"); const u=await invoke<string|null>("get_server_url"); setHasRemote(!!(t&&u)); } catch{} })(); }, []);
  useEffect(() => { (async () => { try { setDeviceId(await invoke<string>("get_device_id")); } catch{} })(); }, []);
  useEffect(() => { (async () => { try { const u=await invoke<string|null>("get_username"); if(u)setUsername(u); } catch{} })(); }, [hasRemote]);
  useEffect(() => { if(deviceId)setDeviceName(deviceId.slice(0,8)); }, [deviceId]);

  const loadConfigs = useCallback(async () => { try { setCliConfigs(await invoke<CliConfig[]>("get_cli_configs")); } catch {} }, []);
  const loadHistory = useCallback(async () => { try { const h=await invoke<string[]>("get_dir_history"); setDirHistory(h); if(h.length) setWorkingDir(h[0]); } catch {} }, []);
  const loadPerms = useCallback(async (t:string) => { try { setPermModes(await invoke<PermMode[]>("get_permission_modes",{cliType:t})); setSelectedPerm("default"); } catch {} }, []);
  const refresh = useCallback(async () => { try { setSessions(await invoke<SessionInfo[]>("list_sessions")); } catch {} }, []);

  useEffect(() => { loadConfigs(); loadHistory(); refresh(); const i=setInterval(refresh,3000); return ()=>clearInterval(i); }, [loadConfigs,loadHistory,refresh]);
  useEffect(() => { loadPerms(selectedCli); }, [selectedCli,loadPerms]);
  // 依据历史数据新建: 打开弹窗时预填工作目录和 CLI 类型
  useEffect(() => {
    if (showCreate && typeof showCreate === 'object') {
      if (showCreate.workingDir !== undefined) setWorkingDir(showCreate.workingDir);
      if (showCreate.cliType !== undefined) setSelectedCli(showCreate.cliType);
      setError("");
    }
  }, [showCreate]);

  const activeSession = sessions.find(s=>s.id===activeId);

  // Terminal lifecycle — 固定 cols/rows 对齐 PTY, 不用 FitAddon
  // PTY 宽度不变 → ANSI CUP 光标定位永远准确
  useEffect(() => {
    if (!activeId || !termContainerRef.current) return;
    const activeCliType = activeSession?.cli_type;
    if (!activeCliType) return; // 等待 session 列表加载完毕(cli_type 已知)
    const isClaude = activeCliType === "claude";
    const termCols = isClaude ? 120 : 80;
    const termRows = isClaude ? 40 : 24;
    const term = new Terminal({ cursorBlink:true, fontSize:14, fontFamily:'Menlo,"Cascadia Code",monospace', theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"}, scrollback:10000, convertEol:true, allowTransparency:false, smoothScrollDuration:0, cols: termCols, rows: termRows });
    try{term.loadAddon(new WebglAddon());}catch{}
    term.open(termContainerRef.current); term.focus();
    term.onData(d=>{ invoke("send_input",{sessionId:activeId,data:d}).catch(()=>{}); });
    let unlisten: (()=>void)|undefined;
    listen<string>(`pty:data:${activeId}`,e=>{ try{const bin=atob(e.payload);const bytes=new Uint8Array(bin.length);for(let i=0;i<bin.length;i++)bytes[i]=bin.charCodeAt(i);term.write(bytes);}catch{} }).then(f=>{unlisten=f;});
    listen<number>(`pty:exit:${activeId}`,_=>{ term.writeln("\n\x1b[90m[进程已退出]\x1b[0m"); });
    termRef.current = term;
    // 回放历史: output_buffer 分片 → pty:data 事件流 (与实时输出走同一通道)
    invoke("replay_session_history", { sessionId: activeId }).catch(()=>{});
    return () => { unlisten?.(); term.dispose(); };
  }, [activeId, activeSession?.cli_type]);

  const handlePickDir = async () => { try { const p=await invoke<string|null>("pick_directory"); if(p){ setWorkingDir(p); await invoke("add_dir_history",{dir:p}); setDirHistory(await invoke<string[]>("get_dir_history")); } } catch {} };
  const toggleDir = async (dir:string) => {
    if (expandedDirs[dir]) { const next={...expandedDirs}; delete next[dir]; setExpandedDirs(next); return; }
    try { const ds=await invoke<DirSession[]>("list_directory_sessions",{directory:dir}); setExpandedDirs({...expandedDirs,[dir]:ds}); } catch {}
  };
  const openHistoryModal = async (dir:string) => {
    setHistoryModalDir(dir);
    try { setHistoryModalSessions(await invoke<DirSession[]>("list_directory_sessions",{directory:dir})); } catch { setHistoryModalSessions([]); }
    setShowHistoryModal(true);
  };
  const handleRemoveDir = async (dir:string) => {
    await invoke("remove_dir_history",{dir});
    setDirHistory(prev=>prev.filter(d=>d!==dir));
    const next={...expandedDirs}; delete next[dir]; setExpandedDirs(next);
  };
  const resumeSession = async (dir:string, ds:DirSession) => {
    const sid = await invoke<string>("create_session",{cliType:"claude",workingDir:dir,cols:80,rows:24,extraArgs:["--resume",ds.id],sessionName:`Resume ${ds.id.slice(0,8)}`});
    await refresh(); setActiveId(sid);
  };

  const handleCreate = async () => {
    if(!workingDir.trim()){ setError("请选择工作目录"); return; }
    setError(""); setLoading(true);
    try {
      const mode = permModes.find(m=>m.id===selectedPerm);
      const sid = await invoke<string>("create_session",{cliType:selectedCli,workingDir,cols:80,rows:24,extraArgs:mode?.args??[],sessionName:sessionName||null});
      await invoke("add_dir_history",{dir:workingDir}); await refresh();
      setShowCreate(false); setActiveId(sid);
    } catch(e){ setError(String(e)); } finally { setLoading(false); }
  };

  const handleKill = async (sid:string) => { await invoke("kill_session",{sessionId:sid}); await refresh(); if(activeId===sid) setActiveId(null); };
  const handleRename = async (sid:string) => { await invoke("rename_session",{sessionId:sid,newName:renameName}); setRenameId(null); await refresh(); };
  const handleLogin = async () => {
    setLoginErr("");
    try {
      const ep = isRegister?"/api/auth/register":"/api/auth/login";
      const resp = await fetch(`${loginForm.server}${ep}`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({username:loginForm.user,password:loginForm.pass})});
      const data = await resp.json();
      if(!resp.ok){ setLoginErr(data.message||"请求失败"); return; }
      await invoke("save_token",{token:data.token}); await invoke("save_server_url",{url:loginForm.server});
      await invoke("save_username",{username:data.user.username}); setUsername(data.user.username);
      setHasRemote(true); setShowLogin(false);
      // 登录后自动建立设备连接
      try { await invoke("start_remote_connection"); } catch(e) { console.error("Auto-connect failed:",e); }
    } catch { setLoginErr("无法连接服务器"); }
  };

  const handleLogout = async () => {
    try { await invoke("stop_remote_connection"); } catch {}
    await invoke("clear_token");
    setHasRemote(false); setUsername(""); setDeviceName(deviceId.slice(0,8));
  };

  const handleDeviceRename = async () => {
    const name = deviceNameInput.trim();
    if (!name || !deviceId) return;
    try {
      await invoke("rename_device", { deviceId, newName: name });
      setDeviceName(name); setEditDeviceName(false);
    } catch (e: any) { setLoginErr(e?.toString()||"重命名失败"); }
  };

  return (
    <div className="dash">
      {/* ====== 左侧栏 ====== */}
      <aside className="side">
        <div className="side-top"><h1 className="logo">⚡ CLI Remote</h1>
          <span className={`badge badge-${remote.status === "Connected" ? "on" : remote.status === "Connecting" || remote.status === "Reconnecting" ? "pending" : "off"}`}>
            {remote.status === "Connected" ? "🟢" : remote.status === "Connecting" ? "⏳" : remote.status === "Reconnecting" ? "🔄" : "🏠"}
          </span>
        </div>
        <button className="btn-add" onClick={()=>setShowCreate({})}><span className="add-icon">+</span> 新建会话</button>

        {/* 活跃会话 */}
        <div className="sess-list">
          <div className="sec-title">活跃会话 ({sessions.length})</div>
          {sessions.map(s=>(
            <div key={s.id} className={`sess-item ${s.id===activeId?"active":""}`} onClick={()=>setActiveId(s.id)}>
              <span className="sess-icon">{CLI_ICONS[s.cli_type]||"❓"}</span>
              <div className="sess-body">
                {renameId===s.id ? (
                  <input className="rename-inp" value={renameName} onChange={e=>setRenameName(e.target.value)} onBlur={()=>handleRename(s.id)} onKeyDown={e=>{if(e.key==="Enter") handleRename(s.id);}} onClick={e=>e.stopPropagation()} autoFocus />
                ) : (
                  <span className="sess-name" onDoubleClick={e=>{e.stopPropagation();setRenameId(s.id);setRenameName(s.name);}}>{s.name||CLI_LABELS[s.cli_type]}</span>
                )}
                <span className="sess-path">{s.working_dir.split("\\").pop()} · {statusText(s)}</span>
              </div>
              <button className="sess-clone" onClick={e=>{e.stopPropagation();setShowCreate({cliType:s.cli_type,workingDir:s.working_dir});}} title="基于此新建">📋</button>
              <button className="sess-kill" onClick={e=>{e.stopPropagation();handleKill(s.id);}}>⏻</button>
            </div>
          ))}
        </div>

        {/* 文件夹/目录 */}
        <div className="dir-list">
          <div className="sec-title">📁 文件夹</div>
          {dirHistory.map(dir=>(
            <div key={dir}>
              <div className="dir-item">
                <span className="dir-click" onClick={()=>toggleDir(dir)}>
                  <span className={`dir-arrow ${expandedDirs[dir]?"open":""}`}>▸</span>
                  <span className="dir-name">{dir.split("\\").pop()||dir}</span>
                </span>
                <button className="dir-hist-btn" onClick={e=>{e.stopPropagation();openHistoryModal(dir);}} title="历史记录">🕐</button>
                <button className="dir-rm-btn" onClick={e=>{e.stopPropagation();handleRemoveDir(dir);}} title="移除">✕</button>
              </div>
              {expandedDirs[dir] && (
                <div className="dir-sessions">
                  {expandedDirs[dir].length===0 && <div className="dir-empty">无历史会话</div>}
                  {expandedDirs[dir].map(ds=>(
                    <div key={ds.id} className="dir-sess" onClick={()=>resumeSession(dir,ds)}>
                      <span className="dir-sess-time">{ds.modified}</span>
                      <span className="dir-sess-text">{ds.summary||ds.id.slice(0,12)}</span>
                      <button className="dir-sess-new" onClick={e=>{e.stopPropagation();setShowCreate({workingDir:dir});}} title="基于此新建会话">+</button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          ))}
        </div>

        <div className="side-bot">
          {/* 账号信息 */}
          {username && (
            <div className="side-account">
              <span className="account-icon">👤</span>
              <span className="account-name">{username}</span>
            </div>
          )}
          {/* 设备名称 + 设备ID */}
          {deviceId && (
            <div className="device-id-bar">
              {editDeviceName ? (
                <div className="dev-name-edit">
                  <input value={deviceNameInput} onChange={e=>setDeviceNameInput(e.target.value)}
                    onKeyDown={e=>{if(e.key==="Enter")handleDeviceRename();if(e.key==="Escape")setEditDeviceName(false);}}
                    autoFocus className="dev-name-inp" placeholder="设备名称" />
                  <button onClick={handleDeviceRename} className="dev-name-ok">✓</button>
                  <button onClick={()=>setEditDeviceName(false)} className="dev-name-cancel">✕</button>
                </div>
              ) : (
                <div className="dev-name-display" title="点击复制设备ID" onClick={async()=>{await navigator.clipboard.writeText(deviceId);}}>
                  <span className="dev-label">🖥 {deviceName}</span>
                  <button className="dev-edit-btn" onClick={e=>{e.stopPropagation();setDeviceNameInput(deviceName);setEditDeviceName(true);}} title="重命名">✎</button>
                </div>
              )}
              <span className="dev-val" title={deviceId}>{deviceId.slice(0,16)}...</span>
            </div>
          )}
          {/* 连接状态 */}
          <div className={`conn-status conn-${remote.status === "Connected" ? "on" : remote.status === "Connecting" || remote.status === "Reconnecting" ? "pending" : "off"}`}>
            <span className={`conn-dot conn-dot-${remote.status === "Connected" ? "on" : remote.status === "Connecting" || remote.status === "Reconnecting" ? "pending" : "off"}`} />
            <span className="conn-label">
              {remote.status === "Connected" ? "已连接远程" : remote.status === "Connecting" ? "正在连接..." : remote.status === "Reconnecting" ? "正在重连..." : hasRemote ? "未连接远程" : "本地模式"}
            </span>
          </div>
          {/* 按钮组 */}
          <div className="side-btn-group">
            {!hasRemote ? (
              <button onClick={()=>setShowLogin(true)} className="btn-connect btn-login">登录远程</button>
            ) : remote.status === "Connected" ? (
              <button onClick={remote.disconnect} disabled={remote.loading} className="btn-connect on">断开远程</button>
            ) : remote.status === "Connecting" || remote.status === "Reconnecting" ? (
              <button className="btn-connect loading" disabled><span className="spinner" /> {remote.status === "Connecting" ? "连接中..." : "重连中..."}</button>
            ) : (
              <button onClick={remote.connect} disabled={remote.loading} className="btn-connect">连接远程</button>
            )}
            {hasRemote && (
              <button onClick={handleLogout} className="btn-connect btn-logout">退出登录</button>
            )}
          </div>
        </div>
      </aside>

      {/* ====== 右侧 ====== */}
      <main className="main">
        {activeSession ? (
          <div className="term-panel">
            <div className="term-topbar">
              <span className="term-title">{activeSession.name||CLI_LABELS[activeSession.cli_type]} — {activeSession.working_dir.split("\\").pop()}</span>
              <button className="term-kill" onClick={()=>handleKill(activeSession.id)}>⏻ 终止</button>
            </div>
            <div className="term-wrap" ref={termContainerRef} />
          </div>
        ) : (
          <div className="hero"><h2>选择 CLI 或文件夹开始</h2>
            <div className="cards">{cliConfigs.map(cfg=>{const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
              return <button key={k} className="card" onClick={()=>{setSelectedCli(k);setShowCreate({});}}><span className="card-icon">{CLI_ICONS[k]}</span><span className="card-name">{CLI_LABELS[k]}</span></button>;})}</div>
          </div>
        )}
      </main>

      {/* ====== 新建弹窗 ====== */}
      {showCreate !== false && (
        <div className="md-overlay" onClick={()=>setShowCreate(false)}>
          <div className="md" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>新建会话</h3><button className="md-close" onClick={()=>setShowCreate(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld"><label>CLI 类型</label><select value={selectedCli} onChange={e=>setSelectedCli(e.target.value)}>{cliConfigs.map(cfg=>{const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";return <option key={k} value={k}>{CLI_ICONS[k]} {CLI_LABELS[k]}</option>;})}</select></div>
              {(selectedCli==="claude"||selectedCli==="codex") && permModes.length>0 && <div className="fld"><label>权限模式</label><select value={selectedPerm} onChange={e=>setSelectedPerm(e.target.value)}>{permModes.map(m=><option key={m.id} value={m.id}>{m.label} — {m.description}</option>)}</select></div>}
              <div className="fld"><label>会话名称</label><input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder="可选" /></div>
              <div className="fld"><label>工作目录</label><div className="dir-inp"><input value={workingDir} onChange={e=>setWorkingDir(e.target.value)} placeholder="选择目录..." list="dirs" /><datalist id="dirs">{dirHistory.map(d=><option key={d} value={d} />)}</datalist><button onClick={handlePickDir} className="btn-browse-sm">浏览</button></div>
                <div className="chips">{dirHistory.slice(0,5).map(d=><button key={d} onClick={()=>setWorkingDir(d)} className="chip">{d.split("\\").pop()||d}</button>)}</div></div>
              {error && <div className="err">{error}</div>}
            </div>
            <div className="md-foot"><button onClick={()=>setShowCreate(false)} className="btn-cancel">取消</button><button onClick={handleCreate} disabled={loading||!workingDir.trim()} className="btn-confirm">{loading?"创建中...":"启动"}</button></div>
          </div>
        </div>
      )}

      {/* ====== 登录弹窗 ====== */}
      {/* ====== 历史会话弹窗 ====== */}
      {showHistoryModal && (
        <div className="md-overlay" onClick={()=>setShowHistoryModal(false)}>
          <div className="md md-wide" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>📂 {historyModalDir.split("\\").pop()} — 历史会话</h3><button className="md-close" onClick={()=>setShowHistoryModal(false)}>✕</button></div>
            <div className="md-body">
              {historyModalSessions.length===0 && <div className="dir-empty">无历史记录</div>}
              {historyModalSessions.map(ds=>(
                <div key={ds.id} className="hist-modal-item">
                  <span className="hist-m-time">{ds.modified}</span>
                  <span className="hist-m-sum" onClick={async()=>{ await resumeSession(historyModalDir,ds); setShowHistoryModal(false); }}>{ds.summary||ds.id}</span>
                  <span className="hist-m-id">{ds.id.slice(0,8)}</span>
                  <button className="hist-m-new" onClick={e=>{e.stopPropagation();setShowHistoryModal(false);setShowCreate({workingDir:historyModalDir});}}>基于此新建</button>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}

      {showLogin && (
        <div className="md-overlay" onClick={()=>setShowLogin(false)}>
          <div className="md md-sm" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>{isRegister?"注册":"登录"}</h3><button className="md-close" onClick={()=>setShowLogin(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld"><label>服务器</label><input value={loginForm.server} onChange={e=>setLoginForm({...loginForm,server:e.target.value})} /></div>
              <div className="fld"><label>用户名</label><input value={loginForm.user} onChange={e=>setLoginForm({...loginForm,user:e.target.value})} /></div>
              <div className="fld"><label>密码</label><input type="password" value={loginForm.pass} onChange={e=>setLoginForm({...loginForm,pass:e.target.value})} /></div>
              {loginErr && <div className="err">{loginErr}</div>}
            </div>
            <div className="md-foot"><button className="btn-cancel" onClick={()=>{setIsRegister(!isRegister);setLoginErr("");}}>{isRegister?"已有账号？登录":"注册"}</button><button onClick={handleLogin} className="btn-confirm">{isRegister?"注册":"登录"}</button></div>
          </div>
        </div>
      )}
    </div>
  );
}
