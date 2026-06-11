import { useState, useEffect, useRef } from "react";
import { useNavigate } from "react-router-dom";
import "./DeviceBinding.css";

export default function DeviceBinding() {
  const [scanResult, setScanResult] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [success, setSuccess] = useState(false);
  const [deviceName, setDeviceName] = useState("");
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const navigateTimeoutRef = useRef<number | null>(null);
  const navigate = useNavigate();

  const serverUrl = localStorage.getItem("serverUrl") || "";
  const token = localStorage.getItem("token") || "";

  // Start camera
  useEffect(() => {
    const startCamera = async () => {
      try {
        const stream = await navigator.mediaDevices.getUserMedia({
          video: { facingMode: "environment" },
        });
        if (videoRef.current) {
          videoRef.current.srcObject = stream;
        }
        streamRef.current = stream;
      } catch {
        setError("无法访问摄像头，请在设置中允许相机权限");
      }
    };
    startCamera();

    return () => {
      if (navigateTimeoutRef.current !== null) {
        window.clearTimeout(navigateTimeoutRef.current);
        navigateTimeoutRef.current = null;
      }
      streamRef.current?.getTracks().forEach((t) => t.stop());
    };
  }, []);

  // Manual binding (for Phase 4 — QR scanning requires a library)
  const handleBindDevice = async () => {
    if (!scanResult && !deviceName) {
      setError("请输入设备ID或扫描二维码");
      return;
    }

    setLoading(true);
    setError("");

    try {
      const deviceId = scanResult || deviceName;
      const resp = await fetch(`${serverUrl}/api/devices/${deviceId}/bind`, {
        method: "POST",
        headers: {
          Authorization: `Bearer ${token}`,
          "Content-Type": "application/json",
        },
      });

      if (resp.ok) {
        setSuccess(true);
        navigateTimeoutRef.current = window.setTimeout(() => {
          navigateTimeoutRef.current = null;
          navigate("/devices");
        }, 1500);
      } else {
        const data = await resp.json();
        setError(data.message || "绑定失败");
      }
    } catch {
      setError("无法连接到服务器");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="binding-page">
      <header className="mobile-header">
        <h1>绑定设备</h1>
        <button className="btn-back-text" onClick={() => navigate("/devices")}>
          取消
        </button>
      </header>

      <div className="binding-content">
        {/* Camera viewfinder */}
        <div className="camera-view">
          <video ref={videoRef} autoPlay playsInline className="camera-feed" />
          <div className="camera-overlay">
            <div className="scan-frame" />
            <p>将设备二维码放入框内</p>
          </div>
        </div>

        {/* Manual entry */}
        <div className="manual-entry">
          <p className="or-divider">— 或手动输入 —</p>
          <input
            type="text"
            value={deviceName}
            onChange={(e) => setDeviceName(e.target.value)}
            placeholder="输入设备ID"
            className="device-id-input"
          />
        </div>

        {error && <div className="error-msg">{error}</div>}
        {success && <div className="success-msg">绑定成功！</div>}

        <button
          onClick={handleBindDevice}
          disabled={loading || (!scanResult && !deviceName)}
          className="btn-bind"
        >
          {loading ? "绑定中..." : "确认绑定"}
        </button>
      </div>
    </div>
  );
}
