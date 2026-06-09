import { useEffect, useRef, useState } from "react";
import { useParams, useNavigate } from "react-router-dom";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "./RemoteTerminal.css";

export default function RemoteTerminal() {
  const { deviceId, sessionId } = useParams<{ deviceId: string; sessionId: string }>();
  const navigate = useNavigate();
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const [sessionCreated, setSessionCreated] = useState(false);
  const [actualSessionId, setActualSessionId] = useState(sessionId || "");
  const [inputText, setInputText] = useState("");

  const serverUrl = localStorage.getItem("serverUrl") || "";
  const token = localStorage.getItem("token") || "";

  useEffect(() => {
    if (!containerRef.current || !deviceId || !serverUrl || !token) return;

    // Init terminal
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 14,
      fontFamily: 'Menlo, Monaco, "Courier New", monospace',
      theme: {
        background: "#0f0f23",
        foreground: "#e0e0e0",
        cursor: "#00d4aa",
      },
      scrollback: 5000,
      convertEol: true,
    });

    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(containerRef.current);
    fitAddon.fit();

    termRef.current = term;

    // Connect WebSocket to server as App
    const wsUrl = serverUrl
      .replace("https://", "wss://")
      .replace("http://", "ws://");
    const ws = new WebSocket(`${wsUrl}/ws/app?token=${token}`);
    wsRef.current = ws;

    ws.onopen = () => {
      term.writeln("\x1b[1;32m✓ 已连接到服务器\x1b[0m");

      // Subscribe to device
      ws.send(JSON.stringify({
        type: "subscribe",
        device_id: deviceId,
      }));

      // Create remote session
      const createReq = {
        type: "command",
        target_device: deviceId,
        request_id: crypto.randomUUID(),
        id: 1,
        method: "session/create",
        params: {
          cli_type: "shell",
          cols: term.cols,
          rows: term.rows,
        },
      };
      ws.send(JSON.stringify(createReq));
    };

    ws.onmessage = (event) => {
      try {
        const msg = JSON.parse(event.data);

        if (msg.type === "event" && msg.event === "stdout") {
          term.write(msg.data);
        } else if (msg.type === "response" && msg.payload?.result?.session_id) {
          const sid = msg.payload.result.session_id;
          setActualSessionId(sid);
          setSessionCreated(true);
          term.writeln(`\x1b[1;36m会话已创建: ${sid.substring(0, 8)}...\x1b[0m`);
        }
      } catch {
        // Raw text
        term.write(event.data);
      }
    };

    ws.onclose = () => {
      term.writeln("\x1b[1;31m连接已断开\x1b[0m");
    };

    // Send input from terminal
    term.onData((data) => {
      const sid = actualSessionId || sessionId || "";
      if (ws.readyState === WebSocket.OPEN && sessionCreated) {
        ws.send(JSON.stringify({
          type: "command",
          target_device: deviceId,
          request_id: crypto.randomUUID(),
          id: Date.now(),
          method: "session/input",
          params: { session_id: sid, data },
        }));
      }
    });

    // Handle resize
    const observer = new ResizeObserver(() => {
      fitAddon.fit();
      const sid = actualSessionId || sessionId || "";
      if (ws.readyState === WebSocket.OPEN && sessionCreated) {
        ws.send(JSON.stringify({
          type: "command",
          target_device: deviceId,
          request_id: crypto.randomUUID(),
          id: Date.now(),
          method: "session/resize",
          params: { session_id: sid, cols: term.cols, rows: term.rows },
        }));
      }
    });
    observer.observe(containerRef.current);

    return () => {
      observer.disconnect();
      ws.close();
      term.dispose();
    };
  }, [deviceId, serverUrl, token]);

  const handleSendInput = () => {
    if (!inputText.trim() || !wsRef.current) return;
    const sid = actualSessionId || sessionId || "";
    if (wsRef.current.readyState === WebSocket.OPEN && sessionCreated) {
      wsRef.current.send(JSON.stringify({
        type: "command",
        target_device: deviceId,
        request_id: crypto.randomUUID(),
        id: Date.now(),
        method: "session/input",
        params: { session_id: sid, data: inputText + "\n" },
      }));
    }
    setInputText("");
  };

  return (
    <div className="remote-terminal-page">
      <header className="rt-header">
        <button className="btn-back" onClick={() => navigate("/devices")}>
          ← 返回
        </button>
        <span className="rt-title">
          {deviceId?.substring(0, 8)}...
        </span>
        <span className={`rt-status ${sessionCreated ? "connected" : ""}`}>
          {sessionCreated ? "已连接" : "连接中..."}
        </span>
      </header>
      <div className="rt-body" ref={containerRef} />
      <div className="rt-input-bar">
        <input
          type="text"
          value={inputText}
          onChange={(e) => setInputText(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") handleSendInput(); }}
          placeholder="输入命令..."
          className="rt-input"
        />
        <button onClick={handleSendInput} className="rt-send-btn">发送</button>
      </div>
    </div>
  );
}
