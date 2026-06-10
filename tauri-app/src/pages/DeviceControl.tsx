import { useState, useEffect, useRef, useCallback } from "react";
import { useParams, useNavigate } from "react-router-dom";
import "./DeviceControl.css";

interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; created_at:string; }
interface DirSession { id:string; modified:string; summary:string; }

function runtime(s: SessionInfo): string {
  try { const ms = Date.now() - new Date(s.created_at).getTime();
    const m = Math.floor(ms/60000); if (m<1) return "刚刚"; if (m<60) return `${m}分`;
    const h = Math.floor(m/60); return `${h}h${m%60}m`; } catch { return ""; } }
function statusText(s: SessionInfo): string {
  if (s.status==="running") return `● ${runtime(s)}`;
  return `○ ${runtime(s)}`; }

const CLI_ICONS: Record<string,string> = { claude:"🧠", codex:"💻", gemini:"💎", shell:"⬛" };

export default function DeviceControl() {
  const { deviceId } = useParams<{ deviceId: string }>();
  const navigate = useNavigate();
  const wsRef = useRef<WebSocket | null>(null);
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [folders, setFolders] = useState<string[]>([]);
  const [expandedDir, setExpandedDir] = useState<string | null>(null);
  const [dirSessions, setDirSessions] = useState<DirSession[]>([]);
  const [showCreate, setShowCreate] = useState(false);
  const [cliType, setCliType] = useState("claude");
  const [workDir, setWorkDir] = useState("");
  const [sessionName, setSessionName] = useState("");

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = useCallback((data:any) => {
    if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(data));
  }, []);
  const sendCmd = useCallback((method:string, params?:any) => {
    send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method,params:params||{}});
  }, [send, deviceId]);

  // WebSocket connection
  useEffect(() => {
    if (!deviceId||!serverUrl||!token) return;
    const ws = new WebSocket(serverUrl.replace("https://","wss://").replace("http://","ws://")+`/ws/app?token=${token}`);
    wsRef.current = ws;
    ws.onopen = () => { send({type:"subscribe",device_id:deviceId}); sendCmd("session/list"); };
    ws.onmessage = (e) => {
      try {
        const m = JSON.parse(e.data);
        if (m.type==="response") {
          const r = m.payload?.result ?? m.result;
          if (r && Array.isArray(r)) {
            const first = r.length > 0 ? (r[0] as any) : null;
            // 区分 session/list (有 status 字段) 和 dir/sessions (有 modified/summary)
            // 空数组默认当作 session/list (比如没有活动会话)
            if (!first || "status" in first) {
              const list = r as any[];
              setSessions(list.map((s:any)=>({id:s.id,name:s.name||s.cli_type,cli_type:s.cli_type,status:s.status,working_dir:s.working_dir,created_at:s.created_at||""})));
              const dirs = [...new Set(list.map((s:any)=>s.working_dir).filter(Boolean))] as string[];
              setFolders(dirs);
            } else {
              setDirSessions(r.map((d:any)=>({id:d.id,modified:d.modified,summary:d.summary})));
            }
          }
        }
      } catch {}
    };
    return () => { ws.close(); };
  }, [deviceId, serverUrl, token, send, sendCmd]);

  // Poll sessions every 3s
  useEffect(() => { const i=setInterval(()=>sendCmd("session/list"),3000); return ()=>clearInterval(i); }, [sendCmd]);

  const handleCreate = () => {
    sendCmd("session/create",{cli_type:cliType,working_dir:workDir||".",cols:80,rows:24});
    setShowCreate(false);
  };

  const handleExpandDir = (dir:string) => {
    if (expandedDir===dir) { setExpandedDir(null); return; }
    setExpandedDir(dir);
    send({type:"command",target_device:deviceId||"",request_id:`ds${Date.now()}`,id:Date.now(),method:"dir/sessions",params:{directory:dir}});
  };

  const handleResume = (sessionId:string, dir:string) => {
    sendCmd("session/create",{cli_type:"claude",working_dir:dir,cols:80,rows:24,extra_args:["--resume",sessionId]});
  };

  return (
    <div className="dc-page">
      <header className="dc-header">
        <button className="dc-back" onClick={()=>navigate("/devices")}>←</button>
        <span className="dc-title">{deviceId?.slice(0,12)}...</span>
        <button className="dc-add" onClick={()=>setShowCreate(!showCreate)}>+</button>
      </header>

      {showCreate && (
        <div className="dc-create-panel">
          <select value={cliType} onChange={e=>setCliType(e.target.value)}>
            <option value="claude">🧠 Claude</option><option value="codex">💻 Codex</option>
            <option value="gemini">💎 Gemini</option><option value="shell">⬛ Shell</option>
          </select>
          <input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder="名称" />
          <input value={workDir} onChange={e=>setWorkDir(e.target.value)} placeholder="目录" />
          <button onClick={handleCreate} className="dc-create-btn">启动</button>
        </div>
      )}

      <div className="dc-section">
        <div className="dc-sec-title">活动会话 ({sessions.length})</div>
        {sessions.map(s=>(
          <div key={s.id} className={`dc-sess ${s.status}`} onClick={()=>navigate(`/terminal/${deviceId}?sid=${s.id}`)}>
            <span>{CLI_ICONS[s.cli_type]||"?"}</span>
            <div className="dc-sess-info">
              <span className="dc-sess-name">{s.name||s.cli_type}</span>
              <span className="dc-sess-dir">{s.working_dir.split("\\").pop()}</span>
            </div>
            <span className="dc-sess-status">{statusText(s)}</span>
          </div>
        ))}
      </div>

      <div className="dc-section">
        <div className="dc-sec-title">📁 文件夹</div>
        {folders.length===0 && <div className="dc-empty">暂无文件夹</div>}
        {folders.map(dir=>(
          <div key={dir}>
            <div className="dc-dir" onClick={()=>handleExpandDir(dir)}>
              <span>{expandedDir===dir?"▾":"▸"}</span>
              <span className="dc-dir-name">{dir.split("\\").pop()||dir}</span>
            </div>
            {expandedDir===dir && dirSessions.map(ds=>(
              <div key={ds.id} className="dc-dir-sess" onClick={()=>handleResume(ds.id,dir)}>
                <span className="dc-ds-time">{ds.modified}</span>
                <span className="dc-ds-text">{ds.summary||ds.id.slice(0,12)}</span>
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
