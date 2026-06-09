import { useEffect, useRef, useCallback } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { invoke } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";

interface UseTerminalOptions {
  sessionId: string;
  onOutput?: (data: string) => void;
}

export function useTerminal({ sessionId, onOutput }: UseTerminalOptions) {
  const terminalRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const initializedRef = useRef(false);

  // 初始化 xterm.js
  const initTerminal = useCallback((): (() => void) | undefined => {
    if (initializedRef.current || !containerRef.current) return undefined;
    initializedRef.current = true;

    const term = new Terminal({
      cursorBlink: true,
      fontSize: 14,
      fontFamily: 'Menlo, Monaco, "Cascadia Code", "Courier New", monospace',
      theme: {
        background: "#0f0f23",
        foreground: "#e0e0e0",
        cursor: "#00d4aa",
        selectionBackground: "#00d4aa44",
        black: "#1a1a2e",
        red: "#ff4757",
        green: "#00d4aa",
        yellow: "#ffa502",
        blue: "#3742fa",
        magenta: "#a855f7",
        cyan: "#06b6d4",
        white: "#e0e0e0",
        brightBlack: "#4a4a6a",
        brightRed: "#ff6b81",
        brightGreen: "#7bed9f",
        brightYellow: "#eccc68",
        brightBlue: "#70a1ff",
        brightMagenta: "#c084fc",
        brightCyan: "#67e8f9",
        brightWhite: "#ffffff",
      },
      allowProposedApi: true,
      scrollback: 10000,
      convertEol: true,
    });

    // Fit addon — 自适应容器
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    fitAddonRef.current = fitAddon;

    // WebGL addon — 硬件加速
    try {
      const webglAddon = new WebglAddon();
      term.loadAddon(webglAddon);
    } catch {
      console.warn("WebGL 不可用，回退到 Canvas 渲染");
    }

    // Web links addon
    const webLinksAddon = new WebLinksAddon();
    term.loadAddon(webLinksAddon);

    // 挂载到 DOM
    term.open(containerRef.current);
    fitAddon.fit();

    // 用户输入 → Tauri command
    term.onData((data) => {
      invoke("send_input", { sessionId, data }).catch(console.error);
    });

    // ResizeObserver 自动适配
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

    // 订阅会话输出事件（通过 Tauri events）
    const unlistenPromise = (async () => {
      const { listen } = await import("@tauri-apps/api/event");
      const eventName = `session-output-${sessionId}`;
      const unlisten = await listen<string>(eventName, (event) => {
        term.write(event.payload);
        onOutput?.(event.payload);
      });
      return unlisten;
    })();

    return () => {
      observer.disconnect();
      term.dispose();
      unlistenPromise.then((unlisten) => unlisten());
    };
  }, [sessionId, onOutput]);

  useEffect(() => {
    const cleanup = initTerminal();
    return () => {
      cleanup?.();
      initializedRef.current = false;
      terminalRef.current = null;
    };
  }, [initTerminal]);

  // 直接写入终端
  const write = useCallback((data: string) => {
    terminalRef.current?.write(data);
  }, []);

  // 聚焦终端
  const focus = useCallback(() => {
    terminalRef.current?.focus();
  }, []);

  // 刷新尺寸
  const fit = useCallback(() => {
    fitAddonRef.current?.fit();
  }, []);

  return { containerRef, write, focus, fit, terminalRef };
}
