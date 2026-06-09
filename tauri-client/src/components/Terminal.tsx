import { useEffect } from "react";
import { useTerminal } from "../hooks/useTerminal";
import "./Terminal.css";

interface TerminalProps {
  sessionId: string;
  onReady?: () => void;
}

export default function Terminal({ sessionId, onReady }: TerminalProps) {
  const { containerRef, focus, fit } = useTerminal({
    sessionId,
  });

  useEffect(() => {
    onReady?.();
  }, [onReady]);

  return (
    <div
      className="terminal-container"
      ref={containerRef}
      onClick={focus}
      onDoubleClick={() => {
        fit();
        focus();
      }}
    />
  );
}
