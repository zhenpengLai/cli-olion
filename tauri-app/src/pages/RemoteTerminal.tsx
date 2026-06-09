import { useEffect, useRef, useState } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "./RemoteTerminal.css";

const CLI_ICONS: Record<string,string> = { claude:"🧠", codex:"💻", gemini:"💎", shell:"⬛" };
interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; }

export default function RemoteTerminal() {
  const { deviceId } = useParams<{ deviceId: string }>();
  const querySid = new URLSearchParams(window.location.hash.split("?")[1]||"").get("sid")||"";
  const navigate = useNavigate();
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const [activeSid, setActiveSid] = useState(querySid);
  const [inputText, setInputText] = useState("");

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = (d:any) => { wsRef.current?.readyState===WebSocket.OPEN && wsRef.current.send(JSON.stringify(d)); };

  // WebSocket
  useEffect(() => {
    if (!deviceId||!serverUrl||!token) return;
    const ws = new WebSocket(serverUrl.replace("https://","wss://").replace("http://","ws://")+`/ws/app?token=${token}`);
    ws.onopen = () => send({type:"subscribe",device_id:deviceId});
    wsRef.current = ws;
    return () => { ws.onopen=ws.onmessage=null; ws.close(); };
  }, [deviceId, serverUrl, token]);

  // xterm
  useEffect(() => {
    if (!containerRef.current || !activeSid) return;
    const el = containerRef.current;
    if (el.children.length>0) return; // already initialized

    const term = new Terminal({ cursorBlink:true, fontSize:14, fontFamily:'Menlo,monospace',
      theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"}, scrollback:5000, convertEol:true });
    const fit = new FitAddon(); term.loadAddon(fit);
    term.open(el); fit.fit();
    term.onData(d=>{ if(activeSid){ const m={type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data:d}}; send(m); }});

    // stdout handler on WS
    const ws = wsRef.current;
    if (ws) {
      const prev = ws.onmessage;
      ws.onmessage = (e) => {
        prev?.call(ws, e);
        try {
          const m = JSON.parse(e.data);
          if (m.type==="event" && m.session_id===activeSid && m.data) term.write(m.data);
        } catch {}
      };
    }

    const obs = new ResizeObserver(()=>fit.fit());
    obs.observe(el);
    termRef.current = term;

    return () => { obs.disconnect(); term.dispose(); };
  }, [activeSid, containerRef.current]);

  const handleSend = () => {
    if (!inputText.trim()||!activeSid) return;
    send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data:inputText+"\n"}});
    setInputText("");
  };

  return (
    <div className="remote-terminal-page">
      <header className="rt-header">
        <button className="btn-back" onClick={()=>navigate("/devices")}>←</button>
        <span className="rt-title">{deviceId?.slice(0,12)}... — {activeSid?.slice(0,8)||"无会话"}</span>
      </header>
      <div className="rt-body" ref={containerRef} />
      <div className="rt-input-bar">
        <input value={inputText} onChange={e=>setInputText(e.target.value)}
          onKeyDown={e=>{if(e.key==="Enter")handleSend()}} placeholder="输入命令..." className="rt-input" />
        <button onClick={handleSend} className="rt-send-btn">发送</button>
      </div>
    </div>
  );
}
