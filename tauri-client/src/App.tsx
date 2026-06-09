import { HashRouter, Routes, Route, Navigate } from "react-router-dom";
import Login from "./pages/Login";
import Dashboard from "./pages/Dashboard";
import SessionTerminal from "./pages/SessionTerminal";
import "./App.css";

function App() {
  return (
    <HashRouter>
      <div className="app">
        <Routes>
          <Route path="/" element={<Navigate to="/dashboard" replace />} />
          <Route path="/login" element={<Login />} />
          <Route path="/dashboard" element={<Dashboard />} />
          <Route path="/session/:id" element={<SessionTerminal />} />
        </Routes>
      </div>
    </HashRouter>
  );
}

export default App;
