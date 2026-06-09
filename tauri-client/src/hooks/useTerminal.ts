import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
}

export function useTerminal({ sessionId }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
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

    try { term.loadAddon(new WebglAddon()); } catch { /* canvas fallback */ }

    term.open(containerRef.current);
    fitAddon.fit();
    term.focus();

    // 2. 创建 Channel 接收后端推送的输出
    const channel = new Channel<string>();
    channel.onmessage = (text) => {
      term.write(text);
    };

    // 3. 调用 create_session 并传入 channel
    invoke("create_session", {
      cliType: "shell", // placeholder, will be called from Dashboard
      workingDir: ".",
      cols: term.cols,
      rows: term.rows,
      extraArgs: [],
      onOutput: channel,
    }).catch((e) => {
      term.writeln("\x1b[31m创建会话失败: " + e + "\x1b[0m");
    });

    // 4. 用户输入 → Rust 后端
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch((e) =>
        term.writeln("\x1b[31m输入错误: " + e + "\x1b[0m")
      );
    });

    // 5. 终端尺寸自适应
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

    return () => {
      observer.disconnect();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);
  const fit = useCallback(() => terminalRef.current?.fitAddon?.fit(), []);

  return { containerRef, focus, fit };
}
