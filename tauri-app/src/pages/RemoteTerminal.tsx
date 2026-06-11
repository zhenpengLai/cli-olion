import { useEffect, useRef, useState, useCallback } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { WebglAddon } from "@xterm/addon-webgl";
import "@xterm/xterm/css/xterm.css";
import "./RemoteTerminal.css";

interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; }
interface TokenStats { input:number; output:number; }

const CLI_LABELS: Record<string,string> = {
  claude: "Claude",
  codex: "Codex",
  gemini: "Gemini",
  shell: "Shell",
};

const HISTORY_RESPONSE_TIMEOUT_MS = 8000;
const MAX_PENDING_FRAME_BYTES = 1_000_000;

const ANSI_RE = /\x1b(?:[@-Z\\-_]|\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1b\\))/g;

function stripTerminalControls(text:string) {
  return text
    .replace(ANSI_RE, "")
    .replace(/[\x00-\x08\x0b-\x1f\x7f]/g, "")
    .trim();
}

function estimateTokens(text:string) {
  const clean = stripTerminalControls(text).replace(/\s+/g, " ");
  if (!clean) return 0;
  const cjk = clean.match(/[\u3400-\u9fff]/g)?.length || 0;
  const latinLike = clean.replace(/[\u3400-\u9fff]/g, "");
  return Math.max(1, Math.ceil(cjk + latinLike.length / 4));
}

function normalizeCommandInput(text:string) {
  return text.replace(/[\r\n]+/g, " ").trim();
}

function toBracketedPaste(text:string) {
  return `\x1b[200~${text.replace(/\x1b\[201~/g, "")}\x1b[201~`;
}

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
  const [tokenStats, setTokenStats] = useState<TokenStats>({ input:0, output:0 });

  const historyPendingRef = useRef(false);
  const pendingFramesRef = useRef<Uint8Array[]>([]);
  const pendingFrameBytesRef = useRef(0);
  const historyReqIdRef = useRef(0);
  const sessionListReqIdRef = useRef(0);
  const tokenStatsRef = useRef<TokenStats>({ input:0, output:0 });
  const tokenStatsRafRef = useRef<number | null>(null);
  const outputDecoderRef = useRef(new TextDecoder());
  const historyTimeoutRef = useRef<number | null>(null);
  const codexEnterTimeoutRef = useRef<number | null>(null);

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = useCallback((d:any) => {
    if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(d));
  }, []);

  const publishTokenStats = useCallback(() => {
    if (tokenStatsRafRef.current !== null) return;
    tokenStatsRafRef.current = requestAnimationFrame(() => {
      tokenStatsRafRef.current = null;
      setTokenStats({ ...tokenStatsRef.current });
    });
  }, []);

  const addTokens = useCallback((kind:keyof TokenStats, text:string) => {
    const count = estimateTokens(text);
    if (!count) return;
    tokenStatsRef.current = {
      ...tokenStatsRef.current,
      [kind]: tokenStatsRef.current[kind] + count,
    };
    publishTokenStats();
  }, [publishTokenStats]);

  const addOutputTokens = useCallback((data:Uint8Array) => {
    addTokens("output", outputDecoderRef.current.decode(data, { stream:true }));
  }, [addTokens]);

  const sendInput = useCallback((data:string) => {
    send({type:"command",target_device:deviceId||"",request_id:`r${Date.now()}`,id:Date.now(),method:"session/input",params:{session_id:activeSid,data}});
  }, [send, deviceId, activeSid]);

  const sendSessionCommand = useCallback((method:string, params:any = {}) => {
    const id = Date.now();
    send({type:"command",target_device:deviceId||"",request_id:`${method}:${id}`,id,method,params});
  }, [send, deviceId]);

  useEffect(() => {
    tokenStatsRef.current = { input:0, output:0 };
    setTokenStats({ input:0, output:0 });
    outputDecoderRef.current = new TextDecoder();
  }, [activeSid]);

  useEffect(() => () => {
    if (tokenStatsRafRef.current !== null) cancelAnimationFrame(tokenStatsRafRef.current);
    if (historyTimeoutRef.current !== null) window.clearTimeout(historyTimeoutRef.current);
    if (codexEnterTimeoutRef.current !== null) window.clearTimeout(codexEnterTimeoutRef.current);
  }, []);

  const clearHistoryPending = useCallback(() => {
    historyPendingRef.current = false;
    pendingFramesRef.current = [];
    pendingFrameBytesRef.current = 0;
    if (historyTimeoutRef.current !== null) {
      window.clearTimeout(historyTimeoutRef.current);
      historyTimeoutRef.current = null;
    }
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
          pendingFrameBytesRef.current += rawData.byteLength;
          while (
            pendingFrameBytesRef.current > MAX_PENDING_FRAME_BYTES &&
            pendingFramesRef.current.length > 0
          ) {
            const dropped = pendingFramesRef.current.shift();
            pendingFrameBytesRef.current -= dropped?.byteLength || 0;
          }
          return;
        }
        addOutputTokens(rawData);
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
          addOutputTokens(hist);
          enqueue(hist);
          for (const frame of pendingFramesRef.current) { addOutputTokens(frame); enqueue(frame); }
          clearHistoryPending();
          flushRaf();
          term.scrollToBottom();
        }
      } catch {}
    };

    ws.onopen = () => {
      setConnected(true);
      send({type:"subscribe",device_id:deviceId});
      if (activeSid) {
        sendSessionCommand("session/watch", { session_id: activeSid });
        const slId = Date.now();
        sessionListReqIdRef.current = slId;
        send({type:"command",target_device:deviceId,request_id:`sl${slId}`,id:slId,method:"session/list",params:{}});
        if (historyTimeoutRef.current !== null) window.clearTimeout(historyTimeoutRef.current);
        historyTimeoutRef.current = window.setTimeout(() => {
          historyTimeoutRef.current = null;
          const reqId = Date.now();
          historyReqIdRef.current = reqId;
          historyPendingRef.current = true;
          pendingFramesRef.current = [];
          pendingFrameBytesRef.current = 0;
          send({type:"command",target_device:deviceId,request_id:`rh${reqId}`,id:reqId,method:"session/output",params:{session_id:activeSid}});
          historyTimeoutRef.current = window.setTimeout(() => {
            clearHistoryPending();
          }, HISTORY_RESPONSE_TIMEOUT_MS);
        }, 150);
      }
    };
    ws.onclose = () => setConnected(false);
    wsRef.current = ws;
    return () => {
      clearHistoryPending();
      if (activeSid) {
        sendSessionCommand("session/unwatch", { session_id: activeSid });
      }
      ws.close();
    };
  }, [deviceId, serverUrl, token, activeSid, send, addOutputTokens, sendSessionCommand, clearHistoryPending]);

  // xterm — 固定 cols/rows = PTY, 不用 FitAddon, 不用 ResizeObserver, 不被容器尺寸影响
  useEffect(() => {
    if (!containerRef.current || !activeSid || !connected || !cliType) return;
    const el = containerRef.current;
    if (el.querySelector(".xterm")) return;

    const isFullTerminal = cliType === "claude" || cliType === "codex";
    const ptyCols = isFullTerminal ? 120 : 80;
    const ptyRows = isFullTerminal ? 40 : 24;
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
      addTokens("input", d);
      sendInput(data);
    });

    // RAF 批写
    let rafBatch: Uint8Array[] = [];
    let rafPending = false;
    let rafId: number | null = null;
    const flushRaf = () => {
      rafPending = false;
      rafId = null;
      if (rafBatch.length === 0) return;
      let total = 0; for (const d of rafBatch) total += d.length;
      const merged = new Uint8Array(total);
      let off = 0; for (const d of rafBatch) { merged.set(d, off); off += d.length; }
      rafBatch = [];
      term.write(merged);
    };
    const enqueue = (data: Uint8Array) => {
      rafBatch.push(data);
      if (!rafPending) {
        rafPending = true;
        rafId = requestAnimationFrame(flushRaf);
      }
    };
    enqueueRef.current = enqueue;
    flushRafRef.current = flushRaf;
    setTermReady(true);

    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      term.dispose();
      termRef.current = null;
      enqueueRef.current = () => {};
      flushRafRef.current = () => {};
      setTermReady(false);
    };
  }, [activeSid, connected, cliType, addTokens, sendInput]);

  const handleSend = () => {
    const command = normalizeCommandInput(inputText);
    if (!command||!activeSid) return;
    addTokens("input", command);
    if (cliType === "codex") {
      sendInput(toBracketedPaste(command));
      if (codexEnterTimeoutRef.current !== null) window.clearTimeout(codexEnterTimeoutRef.current);
      codexEnterTimeoutRef.current = window.setTimeout(() => {
        codexEnterTimeoutRef.current = null;
        sendInput("\r");
      }, 35);
    } else {
      sendInput(`${command}\r`);
    }
    setInputText("");
  };

  const totalTokens = tokenStats.input + tokenStats.output;

  return (
    <div className="remote-terminal-page">
      <header className="rt-header">
        <button className="btn-back" onClick={()=>navigate(`/device/${deviceId}`)} aria-label="返回">←</button>
        <div className="rt-head-main">
          <span className="rt-title">{activeSid?.slice(0,8)||"无会话"} · {CLI_LABELS[cliType]||cliType||"CLI"}</span>
          <span className="rt-subtitle">{deviceId?.slice(0,12)}... · {connected?"已连接":"已断开"}</span>
        </div>
        <div className="rt-token-stats" title="估算 token：输入 / 输出 / 总计">
          <span>入 {tokenStats.input}</span>
          <span>出 {tokenStats.output}</span>
          <b>{totalTokens}</b>
        </div>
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
