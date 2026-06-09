import { useEffect, useRef, useState } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "./RemoteTerminal.css";

const CLI_ICONS: Record<string,string> = { claude:"🧠", codex:"💻", gemini:"💎", shell:"⬛" };

interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; }
interface DirSession { id:string; modified:string; summary:string; }

let msgId = 1;
function rpc(method:string, params?:any){ return {type:"command",target_device:"",request_id:`r${msgId++}`,id:msgId,method,params:params||{}}; }

export default function RemoteTerminal() {
  const { deviceId } = useParams<{ deviceId: string }>();
  const querySid = new URLSearchParams(window.location.hash.split("?")[1]||"").get("sid")||"";
  const navigate = useNavigate();
  const containerRef = useRef<HTMLDivElement>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [activeSid, setActiveSid] = useState(querySid);
  const [showCreate, setShowCreate] = useState(false);
  const [cliType, setCliType] = useState("claude");
  const [workDir, setWorkDir] = useState("");
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [dirSessions, setDirSessions] = useState<DirSession[]>([]);
  const [inputText, setInputText] = useState("");
  const [sessionName, setSessionName] = useState("");

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = (data:any) => { if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(data)); };
  const sendCmd = (method:string, params?:any) => { const m=rpc(method,params); m.target_device=deviceId||""; send(m); };

  // WS connection
  useEffect(() => {
    if (!deviceId || !serverUrl || !token) return;
    const wsUrl = serverUrl.replace("https://","wss://").replace("http://","ws://");
    const ws = new WebSocket(`${wsUrl}/ws/app?token=${token}`);
    wsRef.current = ws;
    ws.onopen = () => { send({type:"subscribe",device_id:deviceId}); sendCmd("session/list"); };
    ws.onmessage = (e) => {
      try {
        const m = JSON.parse(e.data);
        if (m.type==="event" && m.event==="stdout" && m.session_id===activeSid && containerRef.current) {
          // write handled by xterm
        } else if (m.type==="response" && m.payload?.result) {
          const r = m.payload.result;
          if (Array.isArray(r)) setSessions(r.map((s:any)=>({id:s.id,name:s.name||s.cli_type,cli_type:s.cli_type,status:s.status,working_dir:s.working_dir})));
          else if (r.session_id) setActiveSid(r.session_id);
        }
      } catch {}
    };
    ws.onclose = () => {};
    return () => { ws.close(); };
  }, [deviceId, serverUrl, token, activeSid]);

  // xterm
  useEffect(() => {
    if (!containerRef.current) return;
    const term = new Terminal({ cursorBlink:true, fontSize:14, fontFamily:'Menlo,monospace', theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"}, scrollback:5000, convertEol:true });
    const fit = new FitAddon(); term.loadAddon(fit);
    term.open(containerRef.current); fit.fit();
    term.onData(d=>{ if(activeSid) sendCmd("session/input",{session_id:activeSid,data:d}); });
    const obs = new ResizeObserver(()=>{ fit.fit(); });
    obs.observe(containerRef.current);

    // Listen for WS stdout events
    const handler = (e:MessageEvent) => { try{const m=JSON.parse(e.data);if(m.type==="event"&&m.event==="stdout"&&m.session_id===activeSid)term.write(m.data);}catch{} };
    const ws = wsRef.current;
    if (ws) {
      const orig = ws.onmessage;
      ws.onmessage = (e) => { orig?.call(ws, e); handler(e); };
    }

    return () => { obs.disconnect(); term.dispose(); };
  }, [activeSid, containerRef.current]);

  const refreshSessions = () => sendCmd("session/list");
  useEffect(() => { const i=setInterval(refreshSessions,3000); return ()=>clearInterval(i); }, []);

  const handleCreate = () => { sendCmd("session/create",{cli_type:cliType,working_dir:workDir||".",cols:80,rows:24}); setShowCreate(false); refreshSessions(); };
  const handleKill = (sid:string) => { sendCmd("session/kill",{session_id:sid}); setTimeout(refreshSessions,500); };
  const handleResume = (sid:string) => { sendCmd("session/create",{cli_type:"claude",working_dir:workDir||".",cols:80,rows:24,extra_args:["--resume",sid]}); setTimeout(refreshSessions,500); };

  return (
    <div className="remote-terminal-page">
      <header className="rt-header">
        <button className="btn-back" onClick={()=>navigate("/devices")}>←</button>
        <span className="rt-title">{deviceId?.slice(0,12)}...</span>
        <button className="btn-create-sm" onClick={()=>setShowCreate(!showCreate)}>+</button>
      </header>

      {showCreate && (
        <div className="rt-create-panel">
          <select value={cliType} onChange={e=>setCliType(e.target.value)}>
            <option value="claude">🧠 Claude Code</option>
            <option value="codex">💻 Codex CLI</option>
            <option value="gemini">💎 Gemini CLI</option>
            <option value="shell">⬛ Local Shell</option>
          </select>
          <input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder="会话名称" />
          <input value={workDir} onChange={e=>setWorkDir(e.target.value)} placeholder="工作目录" />
          <button onClick={handleCreate} className="btn-create-action">启动</button>
        </div>
      )}

      {/* Session tabs */}
      <div className="rt-tabs">
        {sessions.map(s=>(
          <button key={s.id} className={`rt-tab ${s.id===activeSid?"active":""} ${s.status}`}
            onClick={()=>setActiveSid(s.id)}>
            <span>{CLI_ICONS[s.cli_type]||"?"}</span>
            <span>{s.name||s.cli_type}</span>
          </button>
        ))}
      </div>

      <div className="rt-body" ref={containerRef} />
      <div className="rt-input-bar">
        <input value={inputText} onChange={e=>setInputText(e.target.value)} onKeyDown={e=>{if(e.key==="Enter"){if(activeSid)sendCmd("session/input",{session_id:activeSid,data:inputText+"\n"});setInputText("");}}}
          placeholder="输入命令..." className="rt-input" />
        <button onClick={()=>{if(activeSid)sendCmd("session/input",{session_id:activeSid,data:inputText+"\n"});setInputText("");}} className="rt-send-btn">发送</button>
      </div>
    </div>
  );
}
