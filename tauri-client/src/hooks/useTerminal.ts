import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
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
    });

    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(containerRef.current);
    fitAddon.fit();
    term.focus();

    term.writeln("\x1b[1;32mCLI Terminal Ready\x1b[0m");

    // 输入 → Rust
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch(console.error);
    });

    // 监听 PTY 输出 (Klaudio Panels 方式: base64 编码)
    let unlistenData: UnlistenFn | undefined;
    let unlistenExit: UnlistenFn | undefined;

    listen<string>(`pty:data:${sessionId}`, (event) => {
      try {
        const binary = atob(event.payload);
        const bytes = new Uint8Array(binary.length);
        for (let i = 0; i < binary.length; i++) {
          bytes[i] = binary.charCodeAt(i);
        }
        term.write(bytes);
      } catch { /* decode error */ }
    }).then((fn) => { unlistenData = fn; });

    listen<number>(`pty:exit:${sessionId}`, (_event) => {
      term.writeln("\n\x1b[90m[进程已退出]\x1b[0m");
    }).then((fn) => { unlistenExit = fn; });

    const observer = new ResizeObserver(() => {
      fitAddon.fit();
      invoke("resize_session", { sessionId, cols: term.cols, rows: term.rows }).catch(() => {});
    });
    observer.observe(containerRef.current);

    terminalRef.current = term;

    return () => {
      unlistenData?.();
      unlistenExit?.();
      observer.disconnect();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);

  return { containerRef, focus };
}
