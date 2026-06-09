import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
}

// 将 Array<number> 转换为 Uint8Array
function toBytes(arr: number[]): Uint8Array {
  return new Uint8Array(arr);
}

export function useTerminal({ sessionId }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const pollTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  useEffect(() => {
    if (!containerRef.current || !sessionId) return;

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

    // 欢迎信息
    term.writeln("\x1b[1;32mCLI Terminal Ready\x1b[0m");
    term.writeln("\x1b[90mSession: " + sessionId.substring(0, 8) + "...\x1b[0m");

    // 用户输入 → Rust
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch((e) => {
        term.writeln("\x1b[31mSend err: " + String(e) + "\x1b[0m");
      });
    });

    // 轮询输出
    let pollCount = 0;
    pollTimerRef.current = setInterval(async () => {
      try {
        const data = await invoke<number[]>("read_output", { sessionId });
        pollCount++;
        if (Array.isArray(data) && data.length > 0) {
          const bytes = toBytes(data);
          term.write(bytes);
          // 每次收到数据重置计数
          pollCount = 0;
        }
        // 每 30 次轮询 (~2.4s) 输出诊断信息
        if (pollCount === 1) {
          term.writeln("\x1b[90m[等待进程输出...]\x1b[0m");
        }
        if (pollCount > 50) {
          // 超过 4 秒无输出, 显示调试信息
          try {
            const sessions = await invoke<Array<{ id: string; cli_type: string; status: string }>>("list_sessions");
            const session = sessions.find((s: { id: string }) => s.id === sessionId);
            if (session) {
              term.writeln("\x1b[33m[会话状态: " + session.status + " | 类型: " + session.cli_type + "]\x1b[0m");
            }
          } catch { /* ignore */ }
          pollCount = -100; // 不再重复显示
        }
      } catch (e) {
        // 首次错误才显示
        if (pollCount === 1) {
          term.writeln("\x1b[31m[轮询错误: " + String(e) + "]\x1b[0m");
        }
      }
    }, 80);

    // ResizeObserver
    const observer = new ResizeObserver(() => {
      fitAddon.fit();
      invoke("resize_session", { sessionId, cols: term.cols, rows: term.rows }).catch(() => {});
    });
    observer.observe(containerRef.current);

    terminalRef.current = term;

    return () => {
      if (pollTimerRef.current) clearInterval(pollTimerRef.current);
      observer.disconnect();
      term.dispose();
    };
  }, [sessionId]);

  const focus = useCallback(() => terminalRef.current?.focus(), []);

  return { containerRef, focus };
}
