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
      if (activeSid) send({type:"command",target_device:deviceId,request_id:`rh${Date.now()}`,id:Date.now(),method:"session/output",params:{session_id:activeSid}});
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
      cursorBlink:true, fontSize:12, fontFamily:'Menlo,monospace',
      theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"},
      scrollback:10000, convertEol:true,
      allowProposedApi: true,
    });
    term.options.fontSize = 12;
    const fit = new FitAddon(); term.loadAddon(fit);
    term.open(el); fit.fit();

    // xterm 键盘输入: 回车 \r 替换 \n
    term.onData(d=>{
      const data = d.replace(/\n/g,"\r");
      send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data}});
    });

    const obs = new ResizeObserver(()=>fit.fit());
    obs.observe(el);

    // Attach stdout + history to WS
    const ws = wsRef.current;
    if (ws) {
      const prev = ws.onmessage;
      ws.onmessage = (e) => {
        prev?.call(ws, e);
        try {
          const m=JSON.parse(e.data);
          if (m.type==="event" && m.session_id===activeSid && typeof m.data==="string") {
            // base64 → Uint8Array (避免 ANSI 在 String/JSON 中断裂)
            try { const b=atob(m.data); const u=new Uint8Array(b.length); for(let i=0;i<b.length;i++)u[i]=b.charCodeAt(i); term.write(u); } catch { term.write(m.data); }
          } else if (m.type==="response" && m.payload?.result && typeof m.payload.result==="string" && m.payload.result.length>0) {
            // session/output history: decode base64 and write all at once
            const binary = atob(m.payload.result);
            const bytes = new Uint8Array(binary.length);
            for (let i=0;i<binary.length;i++) bytes[i]=binary.charCodeAt(i);
            term.write(bytes);
          }
        } catch {}
      };
    }

    return () => { obs.disconnect(); term.dispose(); };
  }, [activeSid, connected]);

  const handleSend = () => {
    if (!inputText.trim()||!activeSid) return;
    send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data:inputText+"\r"}});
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
          onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();handleSend();}}} placeholder="输入命令..." className="rt-input" />
        <button onClick={handleSend} className="rt-send-btn">发送</button>
      </div>
    </div>
  );
}
