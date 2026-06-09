import { useNavigate } from "react-router-dom";

export default function Dashboard() {
  const navigate = useNavigate();

  return (
    <div className="page">
      <h1>Dashboard</h1>
      <p>设备列表和会话管理（Phase 2 实现）</p>
      <button onClick={() => navigate("/session/test")}>
        进入测试终端
      </button>
    </div>
  );
}
