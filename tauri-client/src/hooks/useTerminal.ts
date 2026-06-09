import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
}

export function useTerminal({ sessionId }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const pollTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  useEffect(() => {
    if (!containerRef.current || !sessionId) return;

    // 1. 创建 xterm.js
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 14,
      fontFamily: 'Menlo, Monaco, "Cascadia Code", "Courier New", monospace',
      theme: {
        background: "#0f0f23",
        foreground: "#e0e0e0",
        cursor: "#00d4aa",
      },
      scrollback: 10000,
      convertEol: true,
    });

    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    fitAddonRef.current = fitAddon;

    try { term.loadAddon(new WebglAddon()); } catch { /* fallback */ }

    term.open(containerRef.current);
    fitAddon.fit();
    term.focus();

    // 2. 欢迎信息
    term.writeln("\x1b[1;32m╔══════════════════════════╗\x1b[0m");
    term.writeln("\x1b[1;32m║  CLI Terminal Ready      ║\x1b[0m");
    term.writeln("\x1b[1;32m╚══════════════════════════╝\x1b[0m");

    // 3. 用户输入 → Rust
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch((e) =>
        term.writeln("\x1b[31mInput err: " + e + "\x1b[0m")
      );
    });

    // 4. 轮询 Rust 后端获取输出 (每 80ms)
    pollTimerRef.current = setInterval(async () => {
      try {
        const data = await invoke<number[]>("read_output", { sessionId });
        if (Array.isArray(data) && data.length > 0) {
          term.write(new Uint8Array(data));
        }
      } catch {
        // 静默处理
      }
    }, 80);

    // 5. ResizeObserver
    const observer = new ResizeObserver(() => {
      fitAddon.fit();
      invoke("resize_session", {
        sessionId,
        cols: term.cols,
        rows: term.rows,
      }).catch(() => {});
    });
    observer.observe(containerRef.current);

    terminalRef.current = term;

    // 6. 清理
    return () => {
      if (pollTimerRef.current) clearInterval(pollTimerRef.current);
      observer.disconnect();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);

  return { containerRef, focus };
}
