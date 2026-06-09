import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
}

export function useTerminal({ sessionId }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!containerRef.current || !sessionId) return;

    // 1. 创建 xterm.js 实例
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

    try {
      term.loadAddon(new WebglAddon());
    } catch { /* fallback to canvas */ }

    term.open(containerRef.current);
    fitAddon.fit();

    // 2. 直接写入欢迎信息验证终端渲染
    term.writeln("\x1b[1;32m┌─────────────────────────────┐\x1b[0m");
    term.writeln("\x1b[1;32m│  CLI Remote Terminal Ready   │\x1b[0m");
    term.writeln("\x1b[1;32m│  Session: " + sessionId.substring(0, 8) + "...            │\x1b[0m");
    term.writeln("\x1b[1;32m└─────────────────────────────┘\x1b[0m");
    term.writeln("");

    // 3. 用户输入 → Rust 后端
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch((e) =>
        term.writeln("\x1b[31mInput error: " + e + "\x1b[0m")
      );
    });

    // 4. 监听 Rust 后端推送的输出事件
    const eventName = `session-output-${sessionId}`;
    let unlisten: (() => void) | undefined;

    listen<string>(eventName, (event) => {
      term.write(event.payload);
    }).then((fn) => {
      unlisten = fn;
      term.writeln("\x1b[90m[输出监听已连接]\x1b[0m");
    }).catch((e) => {
      term.writeln("\x1b[31m[事件监听失败: " + e + "]\x1b[0m");
    });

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
      observer.disconnect();
      unlisten?.();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);
  const fit = useCallback(() => fitAddonRef.current?.fit(), []);

  return { containerRef, focus, fit };
}
