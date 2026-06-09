import { useEffect, useRef, useState } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "./RemoteTerminal.css";

interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; }

export default function RemoteTerminal() {
  const { deviceId } = useParams<{ deviceId: string }>();
  const querySid = new URLSearchParams(window.location.hash.split("?")[1]||"").get("sid")||"";
  const navigate = useNavigate();
  const containerRef = useRef<HTMLDivElement>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const [activeSid] = useState(querySid);
  const [inputText, setInputText] = useState("");
  const [connected, setConnected] = useState(false);
  const pendingHistory = useRef<string | null>(null);

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = (d:any) => { if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(d)); };

  // WebSocket
  useEffect(() => {
    if (!deviceId||!serverUrl||!token) return;
    const ws = new WebSocket(serverUrl.replace("https://","wss://").replace("http://","ws://")+`/ws/app?token=${token}`);
    ws.onopen = () => {
      setConnected(true);
      send({type:"subscribe",device_id:deviceId});
      // Load scrollback history
      if (activeSid) send({type:"command",target_device:deviceId,request_id:`rh${Date.now()}`,id:Date.now(),method:"session/output",params:{session_id:activeSid}});
    };
    ws.onmessage = (e) => {
      try {
        const m = JSON.parse(e.data);
        if (m.type==="response" && m.payload?.result && typeof m.payload.result==="string") {
          try { atob(m.payload.result); } catch { return; }
          pendingHistory.current = m.payload.result;
        }
      } catch {}
    };
    ws.onclose = () => setConnected(false);
    wsRef.current = ws;
    return () => { ws.close(); };
  }, [deviceId, serverUrl, token]);

  // xterm
  useEffect(() => {
    if (!containerRef.current || !activeSid || !connected) return;
    const el = containerRef.current;
    if (el.querySelector(".xterm")) return;

    const term = new Terminal({
      cursorBlink:true, fontSize:14, fontFamily:'Menlo,monospace',
      theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"},
      scrollback:5000, convertEol:true, rows:24, cols:80,
    });
    const fit = new FitAddon(); term.loadAddon(fit);
    term.open(el); fit.fit();

    // Load scrollback history
    if (pendingHistory.current) {
      try { term.write(new Uint8Array([...atob(pendingHistory.current)].map(c=>c.charCodeAt(0)))); } catch {}
    }

    term.onData(d=>{ send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data:d}}); });

    const obs = new ResizeObserver(()=>fit.fit());
    obs.observe(el);

    // Attach stdout to WS
    const ws = wsRef.current;
    if (ws) {
      const prev = ws.onmessage;
      ws.onmessage = (e) => {
        prev?.call(ws, e);
        try { const m=JSON.parse(e.data); if(m.type==="event"&&m.session_id===activeSid) term.write(m.data||""); } catch {}
      };
    }

    return () => { obs.disconnect(); term.dispose(); };
  }, [activeSid, connected]);

  const handleSend = () => {
    if (!inputText.trim()||!activeSid) return;
    send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data:inputText+"\n"}});
    setInputText("");
  };

  return (
    <div className="remote-terminal-page">
      <header className="rt-header">
        <button className="btn-back" onClick={()=>navigate("/devices")}>←</button>
        <span className="rt-title">{deviceId?.slice(0,12)}... — {activeSid?.slice(0,8)||"无会话"} {connected?"":"(断开)"}</span>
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
