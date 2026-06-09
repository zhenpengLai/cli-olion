import { useParams } from "react-router-dom";

export default function SessionTerminal() {
  const { id } = useParams<{ id: string }>();

  return (
    <div className="page">
      <h1>终端会话: {id}</h1>
      <p>终端视图（Phase 2 实现 xterm.js 集成）</p>
    </div>
  );
}
