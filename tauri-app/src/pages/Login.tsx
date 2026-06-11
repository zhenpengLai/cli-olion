// Reuses the same login logic as desktop, adapted for mobile layout
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import "./Login.css";

const DEFAULT_SERVER_URL = "http://10.0.2.2:3000";

function getInitialServerUrl() {
  const saved = localStorage.getItem("serverUrl");
  if (
    !saved ||
    saved === "http://localhost:3000" ||
    saved === "https://localhost:3000" ||
    saved === "http://127.0.0.1:3000" ||
    saved === "https://127.0.0.1:3000"
  ) {
    return DEFAULT_SERVER_URL;
  }
  return saved;
}

export default function Login() {
  const [form, setForm] = useState({
    serverUrl: getInitialServerUrl(),
    username: "",
    password: "",
  });
  const [isRegister, setIsRegister] = useState(false);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const navigate = useNavigate();

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    setLoading(true);

    try {
      const endpoint = isRegister ? "/api/auth/register" : "/api/auth/login";
      const response = await fetch(`${form.serverUrl}${endpoint}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          username: form.username,
          password: form.password,
        }),
      });

      const data = await response.json();
      if (!response.ok) {
        setError(data.message || "请求失败");
        setLoading(false);
        return;
      }

      localStorage.setItem("token", data.token);
      localStorage.setItem("serverUrl", form.serverUrl);
      localStorage.setItem("username", data.user.username);
      localStorage.setItem("userId", data.user.id);

      navigate("/devices");
    } catch {
      setError("无法连接到服务器");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="login-page-mobile">
      <div className="login-card">
        <h1>CLI Remote</h1>
        <p className="subtitle">远程 AI CLI 控制</p>
        <form onSubmit={handleSubmit}>
          <div className="form-group">
            <label>服务器地址</label>
            <input
              type="text"
              value={form.serverUrl}
              onChange={(e) => setForm({ ...form, serverUrl: e.target.value })}
              placeholder="https://your-server.com"
            />
          </div>
          <div className="form-group">
            <label>用户名</label>
            <input
              type="text"
              value={form.username}
              onChange={(e) => setForm({ ...form, username: e.target.value })}
              placeholder="用户名"
            />
          </div>
          <div className="form-group">
            <label>密码</label>
            <input
              type="password"
              value={form.password}
              onChange={(e) => setForm({ ...form, password: e.target.value })}
              placeholder="至少8位"
            />
          </div>
          {error && <div className="error-message">{error}</div>}
          <button type="submit" disabled={loading} className="btn-primary">
            {loading ? "..." : isRegister ? "注册" : "登录"}
          </button>
        </form>
        <p className="toggle-mode">
          <button
            className="link-button"
            onClick={() => { setIsRegister(!isRegister); setError(""); }}
          >
            {isRegister ? "已有账号？登录" : "没有账号？注册"}
          </button>
        </p>
      </div>
    </div>
  );
}
