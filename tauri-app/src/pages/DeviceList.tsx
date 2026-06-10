import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import "./DeviceList.css";

interface Device { device_id: string; device_name: string; online: boolean; last_seen: string; }

export default function DeviceList() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [loading, setLoading] = useState(true);
  const navigate = useNavigate();
  const serverUrl = localStorage.getItem("serverUrl") || "";
  const token = localStorage.getItem("token") || "";
  const username = localStorage.getItem("username") || "";

  const handleLogout = () => {
    localStorage.removeItem("token");
    localStorage.removeItem("username");
    localStorage.removeItem("userId");
    navigate("/login");
  };

  const fetchDevices = useCallback(async () => {
    if (!serverUrl || !token) return;
    try {
      const resp = await fetch(`${serverUrl}/api/devices`, { headers: { Authorization: `Bearer ${token}` } });
      if (resp.ok) setDevices(await resp.json());
    } catch {} finally { setLoading(false); }
  }, [serverUrl, token]);

  useEffect(() => { fetchDevices(); const i = setInterval(fetchDevices, 5000); return () => clearInterval(i); }, [fetchDevices]);

  return (
    <div className="device-list-page">
      <header className="mobile-header">
        <div className="header-left">
          <h1>我的设备</h1>
          {username && <span className="header-user">👤 {username}</span>}
        </div>
        <div className="header-right">
          <button className="btn-scan" onClick={() => navigate("/bind")}>+ 绑定</button>
          <button className="btn-logout-mobile" onClick={handleLogout} title="退出登录">↪</button>
        </div>
      </header>
      <div className="device-list">
        {loading && <p className="status-text">加载中...</p>}
        {!loading && devices.length === 0 && <div className="empty-state"><p>暂无绑定设备</p></div>}
        {devices.map(d => (
          <div key={d.device_id} className={`device-card ${d.online ? "online" : "offline"}`}
            onClick={() => d.online && navigate(`/device/${d.device_id}`)}>
            <div className="device-info">
              <span className={`status-dot ${d.online ? "online" : "offline"}`} />
              <div><div className="device-name">{d.device_name}</div><div className="device-id">{d.device_id.slice(0,12)}...</div></div>
            </div>
            <div className="device-status-text">{d.online ? "在线" : "离线"}</div>
          </div>
        ))}
      </div>
    </div>
  );
}
