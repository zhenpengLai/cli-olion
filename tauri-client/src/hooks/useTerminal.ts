import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { invoke } from "@tauri-apps/api/core";
import { attachLocalTerminalStream } from "../lib/terminalStream";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
}

export function useTerminal({ sessionId }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!containerRef.current || !sessionId) return;

    const term = new Terminal({
      cursorBlink: true,
      fontSize: 14,
      fontFamily: 'Menlo, Monaco, "Cascadia Code", "Courier New", monospace',
      theme: { background: "#0f0f23", foreground: "#e0e0e0", cursor: "#00d4aa" },
      scrollback: 10000,
      convertEol: true,
      cols: 120, rows: 40,
    });

    term.open(containerRef.current);
    term.focus();

    term.writeln("\x1b[1;32mCLI Terminal Ready\x1b[0m");

    // 输入 → Rust
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch(console.error);
    });

    let detachStream: (() => void) | undefined;
    attachLocalTerminalStream(sessionId, term).then((fn) => { detachStream = fn; }).catch(console.error);

    terminalRef.current = term;

    return () => {
      detachStream?.();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);

  return { containerRef, focus };
}
