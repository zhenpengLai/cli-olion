import { HashRouter, Routes, Route, Navigate } from "react-router-dom";
import Login from "./pages/Login";
import DeviceList from "./pages/DeviceList";
import DeviceControl from "./pages/DeviceControl";
import RemoteTerminal from "./pages/RemoteTerminal";
import DeviceBinding from "./pages/DeviceBinding";
import "./App.css";

function App() {
  return (
    <HashRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
      <div className="app-mobile">
        <Routes>
          <Route path="/" element={<Navigate to="/login" replace />} />
          <Route path="/login" element={<Login />} />
          <Route path="/devices" element={<DeviceList />} />
          <Route path="/device/:deviceId" element={<DeviceControl />} />
          <Route path="/bind" element={<DeviceBinding />} />
          <Route path="/terminal/:deviceId" element={<RemoteTerminal />} />
        </Routes>
      </div>
    </HashRouter>
  );
}

export default App;
