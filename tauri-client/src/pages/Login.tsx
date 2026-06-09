import { useState } from "react";
import { useNavigate } from "react-router-dom";
import "./Login.css";

interface LoginState {
  serverUrl: string;
  username: string;
  password: string;
}

export default function Login() {
  const [form, setForm] = useState<LoginState>({
    serverUrl: "https://localhost:3000",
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

      // 保存 token 和服务器地址
      localStorage.setItem("token", data.token);
      localStorage.setItem("serverUrl", form.serverUrl);
      localStorage.setItem("username", data.user.username);
      localStorage.setItem("userId", data.user.id);

      navigate("/dashboard");
    } catch {
      setError("无法连接到服务器，请检查服务器地址");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="login-page">
      <div className="login-card">
        <h1>CLI Remote Manager</h1>
        <p className="subtitle">远程 AI CLI 管理系统</p>

        <form onSubmit={handleSubmit}>
          <div className="form-group">
            <label htmlFor="serverUrl">服务器地址</label>
            <input
              id="serverUrl"
              type="text"
              value={form.serverUrl}
              onChange={(e) =>
                setForm({ ...form, serverUrl: e.target.value })
              }
              placeholder="https://your-server.com"
              required
            />
          </div>

          <div className="form-group">
            <label htmlFor="username">用户名</label>
            <input
              id="username"
              type="text"
              value={form.username}
              onChange={(e) =>
                setForm({ ...form, username: e.target.value })
              }
              placeholder="3-64位字母数字"
              minLength={3}
              maxLength={64}
              required
            />
          </div>

          <div className="form-group">
            <label htmlFor="password">密码</label>
            <input
              id="password"
              type="password"
              value={form.password}
              onChange={(e) =>
                setForm({ ...form, password: e.target.value })
              }
              placeholder="至少8位"
              minLength={8}
              required
            />
          </div>

          {error && <div className="error-message">{error}</div>}

          <button type="submit" disabled={loading} className="btn-primary">
            {loading ? "处理中..." : isRegister ? "注册" : "登录"}
          </button>
        </form>

        <p className="toggle-mode">
          {isRegister ? "已有账号？" : "没有账号？"}
          <button
            type="button"
            className="link-button"
            onClick={() => {
              setIsRegister(!isRegister);
              setError("");
            }}
          >
            {isRegister ? "去登录" : "去注册"}
          </button>
        </p>
      </div>
    </div>
  );
}
