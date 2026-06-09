import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./DeviceQR.css";

interface DeviceQRProps {
  onClose: () => void;
}

export default function DeviceQR({ onClose }: DeviceQRProps) {
  const [deviceId, setDeviceId] = useState("");
  const [serverUrl, setServerUrl] = useState("");

  useEffect(() => {
    (async () => {
      try {
        const id = await invoke<string>("get_device_id");
        const url = await invoke<string | null>("get_server_url");
        setDeviceId(id);
        setServerUrl(url || "");
      } catch (e) {
        console.error("Failed to load device info:", e);
      }
    })();
  }, []);

  const qrData = JSON.stringify({
    device_id: deviceId,
    server_url: serverUrl,
    type: "device_binding",
  });

  return (
    <div className="qr-overlay">
      <div className="qr-modal">
        <h2>绑定设备</h2>
        <p className="qr-device-id">设备: {deviceId.substring(0, 12)}...</p>

        <div className="qr-code-placeholder">
          {/* QR code would be rendered here by qrcode lib */}
          <div className="qr-pattern">
            <div className="qr-inner" />
          </div>
        </div>

        <div className="qr-data-display">
          <p className="qr-label">绑定数据 (手动输入):</p>
          <code className="qr-code-text">{qrData}</code>
        </div>

        <p className="qr-hint">使用手机 App 扫描或手动输入设备 ID 进行绑定</p>

        <button className="qr-close-btn" onClick={onClose}>
          关闭
        </button>
      </div>
    </div>
  );
}
