import { HashRouter, Routes, Route, Navigate } from "react-router-dom";
import Login from "./pages/Login";
import DeviceList from "./pages/DeviceList";
import RemoteTerminal from "./pages/RemoteTerminal";
import DeviceBinding from "./pages/DeviceBinding";
import "./App.css";

function App() {
  return (
    <HashRouter>
      <div className="app-mobile">
        <Routes>
          <Route path="/" element={<Navigate to="/login" replace />} />
          <Route path="/login" element={<Login />} />
          <Route path="/devices" element={<DeviceList />} />
          <Route path="/bind" element={<DeviceBinding />} />
          <Route path="/terminal/:deviceId/:sessionId" element={<RemoteTerminal />} />
        </Routes>
      </div>
    </HashRouter>
  );
}

export default App;
