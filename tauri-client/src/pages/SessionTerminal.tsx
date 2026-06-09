import { useNavigate, useParams } from "react-router-dom";
import Terminal from "../components/Terminal";
import "./SessionTerminal.css";

export default function SessionTerminal() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();

  if (!id) {
    return (
      <div className="page">
        <p>无效的会话 ID</p>
        <button onClick={() => navigate("/dashboard")}>返回</button>
      </div>
    );
  }

  return (
    <div className="terminal-page">
      <header className="terminal-header">
        <button className="btn-back" onClick={() => navigate("/dashboard")}>
          ← 返回
        </button>
        <span className="terminal-title">会话: {id.substring(0, 8)}...</span>
        <span className="terminal-hint">点击终端区域聚焦，直接输入命令</span>
      </header>
      <div className="terminal-body">
        <Terminal sessionId={id} />
      </div>
    </div>
  );
}
