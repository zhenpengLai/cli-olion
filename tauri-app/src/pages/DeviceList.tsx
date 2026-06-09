import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import "./DeviceList.css";

interface Device {
  device_id: string;
  device_name: string;
  online: boolean;
  last_seen: string;
}

export default function DeviceList() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [loading, setLoading] = useState(true);
  const navigate = useNavigate();

  const serverUrl = localStorage.getItem("serverUrl") || "";
  const token = localStorage.getItem("token") || "";
  const userId = localStorage.getItem("userId") || "";

  const fetchDevices = useCallback(async () => {
    if (!serverUrl || !token) return;
    try {
      const resp = await fetch(`${serverUrl}/api/devices`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      if (resp.ok) {
        const data = await resp.json();
        setDevices(data);
      }
    } catch {
      // Server not reachable
    } finally {
      setLoading(false);
    }
  }, [serverUrl, token]);

  useEffect(() => {
    fetchDevices();
    const interval = setInterval(fetchDevices, 5000);
    return () => clearInterval(interval);
  }, [fetchDevices]);

  const handleOpenTerminal = async (deviceId: string) => {
    // Create a remote session on the device via WebSocket
    navigate(`/terminal/${deviceId}/new`);
  };

  return (
    <div className="device-list-page">
      <header className="mobile-header">
        <h1>我的设备</h1>
        <button className="btn-scan" onClick={() => navigate("/bind")}>
          + 绑定设备
        </button>
      </header>

      <div className="device-list">
        {loading && <p className="status-text">加载中...</p>}
        {!loading && devices.length === 0 && (
          <div className="empty-state">
            <p>暂无绑定设备</p>
            <p>点击右上角绑定设备</p>
          </div>
        )}
        {devices.map((device) => (
          <div
            key={device.device_id}
            className={`device-card ${device.online ? "online" : "offline"}`}
            onClick={() => device.online && handleOpenTerminal(device.device_id)}
          >
            <div className="device-info">
              <span className={`status-dot ${device.online ? "online" : "offline"}`} />
              <div>
                <div className="device-name">{device.device_name}</div>
                <div className="device-id">{device.device_id.substring(0, 8)}...</div>
              </div>
            </div>
            <div className="device-status-text">
              {device.online ? "在线" : "离线"}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
