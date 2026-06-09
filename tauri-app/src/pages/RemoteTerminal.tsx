import { useEffect, useRef, useState } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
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
    ws.binaryType = "arraybuffer";
    ws.onopen = () => {
      setConnected(true);
      send({type:"subscribe",device_id:deviceId});
      // 延迟请求历史: 确保服务端 subscribe 已生效再推送事件
      if (activeSid) setTimeout(()=>{
        send({type:"command",target_device:deviceId,request_id:`rh${Date.now()}`,id:Date.now(),method:"session/output",params:{session_id:activeSid}});
      }, 150);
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
      allowTransparency: false,   // 减少合成层开销
      smoothScrollDuration: 0,    // 高吞吐场景关闭平滑滚动
      allowProposedApi: true,
    });
    const fit = new FitAddon(); term.loadAddon(fit);
    try { term.loadAddon(new WebglAddon()); } catch { /* Canvas2D 降级 */ }
    term.open(el); fit.fit();

    // xterm 键盘输入: 回车 \r 替换 \n
    term.onData(d=>{
      const data = d.replace(/\n/g,"\r");
      send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data}});
    });

    const obs = new ResizeObserver(()=>fit.fit());
    obs.observe(el);

    // Attach stdout + history to WS (binary 数据帧直传, 无 base64/JSON 开销)
    const ws = wsRef.current;
    if (ws) {
      const prev = ws.onmessage;
      ws.onmessage = (e) => {
        // 二进制帧: [0x01][4B sid_len][sid_utf8][4B data_len][raw_bytes]
        if (e.data instanceof ArrayBuffer) {
          const view = new DataView(e.data);
          if (view.getUint8(0) !== 0x01) return;
          const sidLen = view.getUint32(1);
          const sid = new TextDecoder().decode(new Uint8Array(e.data, 5, sidLen));
          if (sid !== activeSid) return;
          const dataOff = 5 + sidLen;
          const dataLen = view.getUint32(dataOff);
          term.write(new Uint8Array(e.data, dataOff + 4, dataLen));
          return;
        }
        // 文本消息: JSON 控制 / 兼容旧格式事件
        prev?.call(ws, e);
        try {
          const m=JSON.parse(e.data);
          if (m.type==="event" && m.session_id===activeSid && typeof m.data==="string") {
            try { const raw=atob(m.data); const u=new Uint8Array(raw.length); for(let i=0;i<raw.length;i++)u[i]=raw.charCodeAt(i); term.write(u); } catch { term.write(m.data); }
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
