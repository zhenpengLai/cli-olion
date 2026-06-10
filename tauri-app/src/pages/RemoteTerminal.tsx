import { useEffect, useRef, useState, useCallback } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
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
  const termRef = useRef<Terminal | null>(null);
  const enqueueRef = useRef<(d: Uint8Array) => void>(() => {});
  const flushRafRef = useRef<() => void>(() => {});
  const [activeSid] = useState(querySid);
  const [inputText, setInputText] = useState("");
  const [connected, setConnected] = useState(false);
  const [cliType, setCliType] = useState<string>("");
  const [workingDir, setWorkingDir] = useState<string>("");
  const [termReady, setTermReady] = useState(false);

  const historyPendingRef = useRef(false);
  const pendingFramesRef = useRef<Uint8Array[]>([]);
  const historyReqIdRef = useRef(0);
  const sessionListReqIdRef = useRef(0);

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = useCallback((d:any) => {
    if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(d));
  }, []);

  // WebSocket + onmessage (在 WS 创建时立即设置, 避免消息丢失)
  useEffect(() => {
    if (!deviceId||!serverUrl||!token) return;
    const ws = new WebSocket(serverUrl.replace("https://","wss://").replace("http://","ws://")+`/ws/app?token=${token}`);
    ws.binaryType = "arraybuffer";

    // onmessage 在 WS 对象创建后立即绑定, 不等 onopen
    ws.onmessage = (e) => {
      // 二进制帧: [1B type][4B sid_len][sid_utf8][4B data_len][raw_bytes]
      if (e.data instanceof ArrayBuffer) {
        const view = new DataView(e.data);
        const frameType = view.getUint8(0);
        if (frameType !== 0x01 && frameType !== 0x03) return;
        if (e.data.byteLength < 5) return;
        const sidLen = view.getUint32(1);
        if (e.data.byteLength < 9 + sidLen) return;
        const sid = new TextDecoder().decode(new Uint8Array(e.data, 5, sidLen));
        if (sid !== activeSid) return;
        if (frameType === 0x03) { termRef.current?.write('\x1b[2J\x1b[3J'); return; }
        const dataOff = 5 + sidLen;
        const dataLen = view.getUint32(dataOff);
        if (e.data.byteLength < dataOff + 4 + dataLen) return;
        const rawData = new Uint8Array(e.data, dataOff + 4, dataLen);
        if (historyPendingRef.current) {
          pendingFramesRef.current.push(rawData);
          return;
        }
        enqueueRef.current(rawData);
        return;
      }
      // 文本消息: JSON 控制 / 历史响应
      try {
        const m = JSON.parse(e.data);
        if (m.type !== "response" || !m.payload) return;

        // session/list 响应 → 提取 cli_type + working_dir
        if (m.payload.id === sessionListReqIdRef.current && Array.isArray(m.payload.result)) {
          const s = m.payload.result.find((x:SessionInfo) => x.id === activeSid);
          if (s) { setCliType(s.cli_type); setWorkingDir(s.working_dir); }
          return;
        }

        // 历史响应
        if (m.payload.id === historyReqIdRef.current && m.payload.result?.data) {
          const term = termRef.current;
          const enqueue = enqueueRef.current;
          const flushRaf = flushRafRef.current;
          if (!term) return;
          const bin = atob(m.payload.result.data);
          const hist = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) hist[i] = bin.charCodeAt(i);
          term.write('\x1b[2J\x1b[H');
          enqueue(hist);
          for (const frame of pendingFramesRef.current) { enqueue(frame); }
          pendingFramesRef.current = [];
          historyPendingRef.current = false;
          flushRaf();
          term.scrollToBottom();
        }
      } catch {}
    };

    ws.onopen = () => {
      setConnected(true);
      send({type:"subscribe",device_id:deviceId});
      if (activeSid) {
        const slId = Date.now();
        sessionListReqIdRef.current = slId;
        send({type:"command",target_device:deviceId,request_id:`sl${slId}`,id:slId,method:"session/list",params:{}});
        setTimeout(() => {
          const reqId = Date.now();
          historyReqIdRef.current = reqId;
          historyPendingRef.current = true;
          pendingFramesRef.current = [];
          send({type:"command",target_device:deviceId,request_id:`rh${reqId}`,id:reqId,method:"session/output",params:{session_id:activeSid}});
        }, 150);
      }
    };
    ws.onclose = () => setConnected(false);
    wsRef.current = ws;
    return () => { ws.close(); };
  }, [deviceId, serverUrl, token, activeSid, send]);

  // xterm — 固定 cols/rows = PTY, 不用 FitAddon, 不用 ResizeObserver, 不被容器尺寸影响
  useEffect(() => {
    if (!containerRef.current || !activeSid || !connected || !cliType) return;
    const el = containerRef.current;
    if (el.querySelector(".xterm")) return;

    const ptyCols = cliType === "claude" ? 120 : 80;
    const ptyRows = cliType === "claude" ? 40 : 24;
    const term = new Terminal({
      cursorBlink:true, fontSize:14, fontFamily:'Menlo,monospace',
      theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"},
      scrollback:10000, convertEol:true,
      allowTransparency: false, smoothScrollDuration: 0,
      cols: ptyCols, rows: ptyRows,
    });
    try { term.loadAddon(new WebglAddon()); } catch { /* Canvas2D 降级 */ }
    term.open(el);
    termRef.current = term;

    term.onData(d => {
      const data = d.replace(/\n/g,"\r");
      send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data}});
    });

    // RAF 批写
    let rafBatch: Uint8Array[] = [];
    let rafPending = false;
    const flushRaf = () => {
      rafPending = false;
      if (rafBatch.length === 0) return;
      let total = 0; for (const d of rafBatch) total += d.length;
      const merged = new Uint8Array(total);
      let off = 0; for (const d of rafBatch) { merged.set(d, off); off += d.length; }
      rafBatch = [];
      term.write(merged);
    };
    const enqueue = (data: Uint8Array) => {
      rafBatch.push(data);
      if (!rafPending) { rafPending = true; requestAnimationFrame(flushRaf); }
    };
    enqueueRef.current = enqueue;
    flushRafRef.current = flushRaf;
    setTermReady(true);

    return () => {
      term.dispose();
      termRef.current = null;
      enqueueRef.current = () => {};
      flushRafRef.current = () => {};
      setTermReady(false);
    };
  }, [activeSid, connected, cliType]);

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
        {workingDir && <span className="rt-dir" title={workingDir}>{workingDir}</span>}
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
