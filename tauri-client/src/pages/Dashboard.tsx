import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { useRemoteControl } from "../hooks/useRemoteControl";
import { attachLanTerminalStream, attachLocalTerminalStream } from "../lib/terminalStream";
import "@xterm/xterm/css/xterm.css";
import "./Dashboard.css";

interface CliConfig { name: string; executable: string; args: string[]; }
interface SessionInfo { id: string; name: string; cli_type: string; status: string; working_dir: string; created_at: string; exit_code: number | null; }
interface SessionResourceStat { id:string; name:string; cli_type:string; pid:number; memory_bytes:number; output_buffer_bytes:number; }
interface ResourceStats { app_pid:number; app_memory_bytes:number; webview_memory_bytes:number; process_memory_bytes:number; sessions_memory_bytes:number; sessions:SessionResourceStat[]; }
interface LanPeer { id:string; name:string; addr:string; connected_at:string; }
interface LanHostInfo { status:"stopped"|"running"; bind_addr?:string|null; access_code?:string|null; peers:LanPeer[]; }
interface LanClientInfo { status:"disconnected"|"connecting"|"connected"; server_url?:string|null; client_name:string; }
interface LanSessionInfo { peer_id:string; peer_name:string; id:string; name:string; cli_type:string; status:string; working_dir:string; created_at:string; exit_code:number|null; }
interface RemoteDevice { device_id:string; device_name:string; online:boolean; last_seen:string; created_at?:string; }
interface RemoteSessionInfo { device_id:string; device_name:string; id:string; name:string; cli_type:string; status:string; working_dir:string; created_at:string; exit_code:number|null; }
function runtime(s: SessionInfo): string {
  try { const start = new Date(s.created_at).getTime();
    const end = (s.status==="exited"||s.status==="killed") ? Date.now() : Date.now();
    const ms = end - start;
    const m = Math.floor(ms/60000); if (m<1) return "刚刚";
    if (m<60) return `${m}分钟`;
    const h = Math.floor(m/60); return `${h}h${m%60}m`; } catch { return ""; } }
function statusText(s: SessionInfo): string {
  if (s.status==="running") return `● 运行中 · ${runtime(s)}`;
  if (s.status==="exited"||s.status==="killed") return `○ ${runtime(s)}`;
  return s.status; }
function fmtMem(bytes?: number): string {
  const value = bytes || 0;
  if (!value) return "0 MB";
  if (value < 1024 * 1024) return `${Math.max(1, Math.round(value / 1024))} KB`;
  return `${(value / 1024 / 1024).toFixed(value > 100 * 1024 * 1024 ? 0 : 1)} MB`;
}
function readFrameU32(frame: Uint8Array, offset: number): number {
  return ((frame[offset] << 24) >>> 0) | (frame[offset + 1] << 16) | (frame[offset + 2] << 8) | frame[offset + 3];
}
interface DirSession { id: string; modified: string; summary: string; cli_type?: string; }
interface PermMode { id: string; label: string; description: string; args: string[]; }
type ClientMode = "offline" | "lan_server" | "lan_controlled" | "remote_controlled" | "remote_controller";

const CLI_LABELS: Record<string, string> = { claude: "Claude Code", codex: "Codex CLI", gemini: "Gemini CLI", shell: "Local Shell" };
const MODE_LABELS: Record<ClientMode, string> = {
  offline: "离线模式",
  lan_server: "局域网服务器",
  lan_controlled: "局域网被控终端",
  remote_controlled: "联网被控终端",
  remote_controller: "远程控制端",
};
const FULL_TERMINAL_CLIS = new Set(["claude", "codex"]);
const HISTORY_CLIS = ["claude", "codex"];

export default function Dashboard() {
  const remote = useRemoteControl();
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [cliConfigs, setCliConfigs] = useState<CliConfig[]>([]);
  const [dirHistory, setDirHistory] = useState<string[]>([]);
  const [permModes, setPermModes] = useState<PermMode[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [showCreate, setShowCreate] = useState<false | {cliType?: string; workingDir?: string}>(false);
  const [showLogin, setShowLogin] = useState(false);
  const [showHistoryModal, setShowHistoryModal] = useState(false);
  const [historyModalDir, setHistoryModalDir] = useState("");
  const [historyModalSessions, setHistoryModalSessions] = useState<DirSession[]>([]);
  const [historyModalCli, setHistoryModalCli] = useState("claude");
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyError, setHistoryError] = useState("");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedCli, setSelectedCli] = useState("claude");
  const [selectedPerm, setSelectedPerm] = useState("default");
  const [workingDir, setWorkingDir] = useState("");
  const [sessionName, setSessionName] = useState("");
  const [renameId, setRenameId] = useState<string | null>(null);
  const [renameName, setRenameName] = useState("");
  const [resources, setResources] = useState<ResourceStats | null>(null);
  const [resourceExpanded, setResourceExpanded] = useState(false);
  const [clientMode, setClientMode] = useState<ClientMode>("offline");
  const [showModeSettings, setShowModeSettings] = useState(false);
  const [connectionNotice, setConnectionNotice] = useState("");
  const [lanHost, setLanHost] = useState<LanHostInfo>({status:"stopped",peers:[]});
  const [lanClient, setLanClient] = useState<LanClientInfo>({status:"disconnected",client_name:"Desktop"});
  const [lanSessions, setLanSessions] = useState<LanSessionInfo[]>([]);
  const [lanServerUrl, setLanServerUrl] = useState("127.0.0.1:4317");
  const [lanAccessCode, setLanAccessCode] = useState("");
  const [lanClientName, setLanClientName] = useState("");
  const [lanError, setLanError] = useState("");
  const [activeLan, setActiveLan] = useState<LanSessionInfo | null>(null);
  const [remoteDevices, setRemoteDevices] = useState<RemoteDevice[]>([]);
  const [remoteSessions, setRemoteSessions] = useState<RemoteSessionInfo[]>([]);
  const [activeRemote, setActiveRemote] = useState<RemoteSessionInfo | null>(null);
  const [selectedRemoteDevice, setSelectedRemoteDevice] = useState<string>("");
  const [remoteControlConnected, setRemoteControlConnected] = useState(false);
  const [remoteControlError, setRemoteControlError] = useState("");

  const [hasRemote, setHasRemote] = useState(false);
  const [loginForm, setLoginForm] = useState({ server: "https://localhost:3000", user: "", pass: "" });
  const [loginErr, setLoginErr] = useState("");
  const [deviceId, setDeviceId] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [editDeviceName, setEditDeviceName] = useState(false);
  const [deviceNameInput, setDeviceNameInput] = useState("");
  const [username, setUsername] = useState("");
  const [isRegister, setIsRegister] = useState(false);

  const termRef = useRef<Terminal | null>(null);
  const termContainerRef = useRef<HTMLDivElement | null>(null);
  const remoteControlWsRef = useRef<WebSocket | null>(null);
  const remoteSessionListReqRef = useRef("");
  const activeRemoteRef = useRef<RemoteSessionInfo | null>(null);
  const remoteDevicesRef = useRef<RemoteDevice[]>([]);
  const lanClientStatusRef = useRef(lanClient.status);
  const lanPeerCountRef = useRef(lanHost.peers.length);
  const lastRemoteStatusRef = useRef(remote.status);

  useEffect(() => { (async () => { try { const t=await invoke<string|null>("get_token"); const u=await invoke<string|null>("get_server_url"); setHasRemote(!!(t&&u)); } catch{} })(); }, []);
  useEffect(() => { (async () => { try { setDeviceId(await invoke<string>("get_device_id")); } catch{} })(); }, []);
  useEffect(() => { (async () => { try { const u=await invoke<string|null>("get_username"); if(u)setUsername(u); } catch{} })(); }, [hasRemote]);
  useEffect(() => { if(deviceId)setDeviceName(deviceId.slice(0,8)); }, [deviceId]);
  useEffect(() => { activeRemoteRef.current = activeRemote; }, [activeRemote]);
  useEffect(() => { remoteDevicesRef.current = remoteDevices; }, [remoteDevices]);
  useEffect(() => { lanClientStatusRef.current = lanClient.status; }, [lanClient.status]);
  useEffect(() => { lanPeerCountRef.current = lanHost.peers.length; }, [lanHost.peers.length]);
  useEffect(() => {
    const prev = lastRemoteStatusRef.current;
    if (clientMode === "remote_controlled") {
      if (prev === "Connected" && remote.status !== "Connected") {
        setConnectionNotice(remote.status === "Reconnecting" ? "联网被控连接波动，正在重连。" : "联网被控连接已断开。");
      }
      if (remote.status === "Connected") setConnectionNotice("");
    }
    lastRemoteStatusRef.current = remote.status;
  }, [clientMode, remote.status]);

  const loadConfigs = useCallback(async () => { try { setCliConfigs(await invoke<CliConfig[]>("get_cli_configs")); } catch {} }, []);
  const loadHistory = useCallback(async () => { try { const h=await invoke<string[]>("get_dir_history"); setDirHistory(h); if(h.length) setWorkingDir(h[0]); } catch {} }, []);
  const loadPerms = useCallback(async (t:string) => { try { setPermModes(await invoke<PermMode[]>("get_permission_modes",{cliType:t})); setSelectedPerm("default"); } catch {} }, []);
  const refresh = useCallback(async () => { try { setSessions(await invoke<SessionInfo[]>("list_sessions")); } catch {} }, []);
  const refreshResources = useCallback(async () => { try { setResources(await invoke<ResourceStats>("get_resource_stats")); } catch {} }, []);
  const refreshLan = useCallback(async () => {
    try {
      const [host, client] = await Promise.all([
        invoke<LanHostInfo>("get_lan_host_info"),
        invoke<LanClientInfo>("get_lan_client_info"),
      ]);
      setLanHost(host);
      setLanClient(client);
      if (host.status === "running") {
        setLanSessions(await invoke<LanSessionInfo[]>("list_lan_sessions"));
      } else {
        setLanSessions([]);
      }
      return { host, client };
    } catch {
      return null;
    }
  }, []);
  const remoteServerBase = useCallback(async () => {
    const server = await invoke<string|null>("get_server_url");
    const token = await invoke<string|null>("get_token");
    if (!server || !token) throw new Error("请先登录远程账号");
    return { server, token };
  }, []);
  const refreshRemoteDevices = useCallback(async () => {
    if (!hasRemote) {
      setRemoteDevices([]);
      return;
    }
    try {
      const { server, token } = await remoteServerBase();
      const resp = await fetch(`${server}/api/devices`, { headers: { Authorization: `Bearer ${token}` } });
      if (!resp.ok) throw new Error("读取远程设备失败");
      const devices = await resp.json() as RemoteDevice[];
      setRemoteControlError("");
      if (selectedRemoteDevice) {
        const before = remoteDevicesRef.current.find(d=>d.device_id===selectedRemoteDevice);
        const next = devices.find(d=>d.device_id===selectedRemoteDevice);
        if (before?.online && !next?.online) {
          setConnectionNotice("目标远程设备已离线，当前远程控制会话已断开。");
          setActiveRemote(null);
          setRemoteSessions([]);
        }
      }
      setRemoteDevices(devices);
      setSelectedRemoteDevice(prev => prev || devices.find(d=>d.online && d.device_id!==deviceId)?.device_id || devices.find(d=>d.online)?.device_id || "");
    } catch (e) {
      setRemoteControlError(String(e));
    }
  }, [deviceId, hasRemote, remoteServerBase, selectedRemoteDevice]);

  useEffect(() => { loadConfigs(); loadHistory(); refresh(); const i=setInterval(refresh,3000); return ()=>clearInterval(i); }, [loadConfigs,loadHistory,refresh]);
  useEffect(() => { refreshResources(); const i=setInterval(refreshResources,5000); return ()=>clearInterval(i); }, [refreshResources]);
  useEffect(() => { refreshLan(); const i=setInterval(refreshLan,3000); return ()=>clearInterval(i); }, [refreshLan]);
  useEffect(() => {
    if (clientMode !== "remote_controller") return;
    refreshRemoteDevices();
    const i = setInterval(refreshRemoteDevices, 5000);
    return () => clearInterval(i);
  }, [clientMode, refreshRemoteDevices]);
  useEffect(() => {
    let unlistenPeers: (()=>void)|undefined;
    let unlistenClient: (()=>void)|undefined;
    listen("lan-peers-changed", async () => {
      const before = lanPeerCountRef.current;
      const next = await refreshLan();
      if (clientMode === "lan_server" && next && before > next.host.peers.length) {
        setConnectionNotice("局域网被控端已断开，相关远程会话可能不可用。");
        setActiveLan(null);
      }
    }).then(f=>{unlistenPeers=f;});
    listen("lan-client-status-changed", async () => {
      const before = lanClientStatusRef.current;
      const next = await refreshLan();
      if (clientMode === "lan_controlled" && before === "connected" && next?.client.status === "disconnected") {
        setConnectionNotice("局域网被控连接已断开，请检查主控服务或网络。");
      }
      if (next?.client.status === "connected") setConnectionNotice("");
    }).then(f=>{unlistenClient=f;});
    return () => { unlistenPeers?.(); unlistenClient?.(); };
  }, [clientMode, lanClient.status, refreshLan]);
  useEffect(() => { loadPerms(selectedCli); }, [selectedCli,loadPerms]);
  // 依据历史数据新建: 打开弹窗时预填工作目录和 CLI 类型
  useEffect(() => {
    if (showCreate && typeof showCreate === 'object') {
      if (showCreate.workingDir !== undefined) setWorkingDir(showCreate.workingDir);
      if (showCreate.cliType !== undefined) setSelectedCli(showCreate.cliType);
      setError("");
    }
  }, [showCreate]);

  const sendRemoteControl = useCallback((data:any) => {
    if (remoteControlWsRef.current?.readyState === WebSocket.OPEN) {
      remoteControlWsRef.current.send(JSON.stringify(data));
    }
  }, []);
  const sendRemoteCommand = useCallback((device:string, method:string, params:any = {}, requestId?:string) => {
    const id = Date.now();
    const rid = requestId || `${method}:${id}:${Math.floor(Math.random()*1000)}`;
    sendRemoteControl({type:"command",target_device:device,request_id:rid,id,method,params});
    return rid;
  }, [sendRemoteControl]);

  useEffect(() => {
    if (clientMode !== "remote_controller" || !hasRemote || !selectedRemoteDevice) return;
    let closed = false;
    (async () => {
      try {
        const { server, token } = await remoteServerBase();
        if (closed) return;
        const wsUrl = `${server.replace("https://","wss://").replace("http://","ws://")}/ws/app?token=${encodeURIComponent(token)}`;
        const ws = new WebSocket(wsUrl);
        ws.binaryType = "arraybuffer";
        remoteControlWsRef.current = ws;
        ws.onopen = () => {
          setRemoteControlConnected(true);
          setRemoteControlError("");
          setConnectionNotice("");
          ws.send(JSON.stringify({type:"subscribe",device_id:selectedRemoteDevice}));
          const requestId = `remote-session-list:${Date.now()}`;
          remoteSessionListReqRef.current = requestId;
          ws.send(JSON.stringify({type:"command",target_device:selectedRemoteDevice,request_id:requestId,id:Date.now(),method:"session/list",params:{}}));
        };
        ws.onclose = () => {
          setRemoteControlConnected(false);
          setActiveRemote(null);
          setRemoteSessions([]);
          if (remoteControlWsRef.current === ws) remoteControlWsRef.current = null;
          if (!closed && clientMode === "remote_controller") {
            setConnectionNotice("远程控制端连接已断开，请检查服务端或网络。");
          }
        };
        ws.onerror = () => {
          setRemoteControlError("远程控制连接失败");
          setConnectionNotice("远程控制连接失败，请检查服务端地址、登录状态或网络。");
        };
        ws.onmessage = (event) => {
          if (event.data instanceof ArrayBuffer) {
            const frame = new Uint8Array(event.data);
            const currentRemote = activeRemoteRef.current;
            if (!currentRemote || frame.length < 9) return;
            const frameType = frame[0];
            if (frameType !== 0x01 && frameType !== 0x03) return;
            const sidLen = readFrameU32(frame, 1);
            const sidStart = 5;
            const sidEnd = sidStart + sidLen;
            if (sidEnd + 4 > frame.length) return;
            const sid = new TextDecoder().decode(frame.subarray(sidStart, sidEnd));
            if (sid !== currentRemote.id) return;
            const dataLen = readFrameU32(frame, sidEnd);
            const dataStart = sidEnd + 4;
            if (dataStart + dataLen > frame.length) return;
            termRef.current?.write(frame.subarray(dataStart, dataStart + dataLen));
            return;
          }
          try {
            const msg = JSON.parse(event.data);
            if (msg.type !== "response" || !msg.payload) return;
            if (msg.request_id === remoteSessionListReqRef.current && Array.isArray(msg.payload.result)) {
              const next = (msg.payload.result as any[]).map(s=>({
                device_id:selectedRemoteDevice,
                device_name:remoteDevicesRef.current.find(d=>d.device_id===selectedRemoteDevice)?.device_name || selectedRemoteDevice,
                id:s.id,
                name:s.name || s.cli_type,
                cli_type:s.cli_type,
                status:s.status,
                working_dir:s.working_dir,
                created_at:s.created_at || "",
                exit_code:s.exit_code ?? null,
              }));
              setRemoteSessions(next);
              return;
            }
          } catch {}
        };
      } catch (e) {
        setRemoteControlError(String(e));
      }
    })();
    return () => {
      closed = true;
      const ws = remoteControlWsRef.current;
      if (ws?.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({type:"unsubscribe",device_id:selectedRemoteDevice}));
      }
      ws?.close();
      remoteControlWsRef.current = null;
      setRemoteControlConnected(false);
      setRemoteSessions([]);
      setActiveRemote(null);
    };
  }, [clientMode, hasRemote, remoteServerBase, selectedRemoteDevice]);

  const activeSession = sessions.find(s=>s.id===activeId);
  const activeResource = resources?.sessions.find(s=>s.id===activeId);

  // Terminal lifecycle: let xterm fill the available panel and keep PTY in sync.
  useEffect(() => {
    const currentLan = activeLan;
    const currentRemote = activeRemote;
    const currentLocalId = activeId;
    if ((!currentLocalId && !currentLan && !currentRemote) || !termContainerRef.current) return;
    const activeCliType = currentRemote?.cli_type || currentLan?.cli_type || activeSession?.cli_type;
    if (!activeCliType) return; // 等待 session 列表加载完毕(cli_type 已知)
    const isFullTerminal = FULL_TERMINAL_CLIS.has(activeCliType);
    const container = termContainerRef.current;
    const term = new Terminal({ cursorBlink:true, fontSize:isFullTerminal ? 13 : 14, fontFamily:'Menlo,"Cascadia Code",monospace', theme:{background:"#0f0f23",foreground:"#e0e0e0",cursor:"#00d4aa"}, scrollback:10000, convertEol:!isFullTerminal, allowTransparency:false, smoothScrollDuration:0, cols:isFullTerminal ? 120 : 80, rows:isFullTerminal ? 40 : 24 });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    try{
      const webglAddon = new WebglAddon();
      webglAddon.onContextLoss(() => webglAddon.dispose());
      term.loadAddon(webglAddon);
    }catch{}
    term.open(container);
    term.focus();

    let lastSize = { cols: 0, rows: 0 };
    let resizeRaf = 0;
    let attachRaf = 0;
    const refreshViewport = () => term.refresh(0, Math.max(0, term.rows - 1));
    const runFitAndResize = () => {
      try {
        const proposed = fitAddon.proposeDimensions();
        if (!proposed || proposed.cols <= 0 || proposed.rows <= 0) return;
        fitAddon.fit();
        const next = { cols: term.cols, rows: term.rows };
        if (next.cols > 0 && next.rows > 0 && (next.cols !== lastSize.cols || next.rows !== lastSize.rows)) {
          lastSize = next;
          refreshViewport();
          if (currentRemote) {
            sendRemoteCommand(currentRemote.device_id, "session/resize", {session_id:currentRemote.id, cols:next.cols, rows:next.rows});
          } else if (currentLan) {
            invoke("lan_resize_session", { peerId: currentLan.peer_id, sessionId: currentLan.id, cols: next.cols, rows: next.rows }).catch(()=>{});
          } else {
            invoke("resize_session", { sessionId: currentLocalId, cols: next.cols, rows: next.rows }).catch(()=>{});
          }
        }
      } catch {}
    };
    const fitAndResize = () => {
      if (resizeRaf) cancelAnimationFrame(resizeRaf);
      resizeRaf = requestAnimationFrame(runFitAndResize);
    };
    runFitAndResize();
    const resizeObserver = new ResizeObserver(fitAndResize);
    resizeObserver.observe(container);

    term.onData(d=>{
      if (currentRemote) sendRemoteCommand(currentRemote.device_id, "session/input", {session_id:currentRemote.id,data:d});
      else if (currentLan) invoke("lan_send_input",{peerId:currentLan.peer_id,sessionId:currentLan.id,data:d}).catch(()=>{});
      else invoke("send_input",{sessionId:currentLocalId,data:d}).catch(()=>{});
    });
    let disposed = false;
    let detachStream: (()=>void)|undefined;
    let unlistenExit: (()=>void)|undefined;
    const attachStream = (promise: Promise<()=>void>) => {
      promise
        .then(detach => {
          if (disposed) {
            detach();
          } else {
            detachStream = detach;
          }
        })
        .catch(()=>{});
    };
    attachRaf = requestAnimationFrame(() => {
      if (disposed) return;
      runFitAndResize();
      if (currentRemote) {
        // Remote controller output arrives through /ws/app binary frames.
      } else if (currentLan) {
        attachStream(attachLanTerminalStream(currentLan.peer_id, currentLan.id, term));
      } else if (currentLocalId) {
        attachStream(attachLocalTerminalStream(currentLocalId, term));
        listen<number>(`pty:exit:${currentLocalId}`,_=>{ term.writeln("\n\x1b[90m[进程已退出]\x1b[0m"); }).then(f=>{
          if (disposed) f();
          else unlistenExit=f;
        });
      }
    });
    termRef.current = term;
    if (currentRemote) {
      sendRemoteCommand(currentRemote.device_id, "session/watch", {session_id:currentRemote.id});
      sendRemoteCommand(currentRemote.device_id, "session/replay", {session_id:currentRemote.id});
    } else if (currentLan) {
      invoke("lan_watch_session", { peerId: currentLan.peer_id, sessionId: currentLan.id }).catch(()=>{});
      invoke("lan_replay_session_history", { peerId: currentLan.peer_id, sessionId: currentLan.id }).catch(()=>{});
    } else {
      // Local history is replayed automatically by the binary terminal stream.
    }
    return () => {
      disposed = true;
      resizeObserver.disconnect();
      if (resizeRaf) cancelAnimationFrame(resizeRaf);
      if (attachRaf) cancelAnimationFrame(attachRaf);
      detachStream?.();
      unlistenExit?.();
      if (currentRemote) sendRemoteCommand(currentRemote.device_id, "session/unwatch", {session_id:currentRemote.id});
      if (currentLan) invoke("lan_unwatch_session", { peerId: currentLan.peer_id, sessionId: currentLan.id }).catch(()=>{});
      term.dispose();
    };
  }, [activeId, activeSession?.cli_type, activeLan, activeRemote, sendRemoteCommand]);

  const handlePickDir = async () => { try { const p=await invoke<string|null>("pick_directory"); if(p){ setWorkingDir(p); await invoke("add_dir_history",{dir:p}); setDirHistory(await invoke<string[]>("get_dir_history")); } } catch {} };
  const loadHistoryModalSessions = useCallback(async (dir:string, cliType:string) => {
    setHistoryLoading(true);
    setHistoryError("");
    try {
      setHistoryModalSessions(await invoke<DirSession[]>("list_directory_sessions",{directory:dir,cliType}));
    } catch (e) {
      setHistoryModalSessions([]);
      setHistoryError(String(e));
    } finally {
      setHistoryLoading(false);
    }
  }, []);
  const openHistoryModal = async (dir:string) => {
    setHistoryModalDir(dir);
    setHistoryModalCli("claude");
    setHistoryModalSessions([]);
    setHistoryError("");
    setShowHistoryModal(true);
    await loadHistoryModalSessions(dir, "claude");
  };
  const handleHistoryCliChange = async (cliType:string) => {
    setHistoryModalCli(cliType);
    if (historyModalDir) await loadHistoryModalSessions(historyModalDir, cliType);
  };
  const handleRemoveDir = async (dir:string) => {
    await invoke("remove_dir_history",{dir});
    setDirHistory(prev=>prev.filter(d=>d!==dir));
  };
  const resumeArgsForCli = (cliType:string, sessionId:string) => {
    if (cliType === "codex") return ["resume", sessionId];
    return ["--resume", sessionId];
  };
  const resumeSession = async (dir:string, cliType:string, ds:DirSession) => {
    const sid = await invoke<string>("create_session",{
      cliType,
      workingDir:dir,
      cols:120,
      rows:40,
      extraArgs:resumeArgsForCli(cliType, ds.id),
      sessionName:`Resume ${ds.id.slice(0,8)}`,
    });
    await refresh(); setActiveId(sid);
  };

  const handleCreate = async () => {
    if(!workingDir.trim()){ setError("请选择工作目录"); return; }
    setError(""); setLoading(true);
    try {
      const mode = permModes.find(m=>m.id===selectedPerm);
      const sid = await invoke<string>("create_session",{cliType:selectedCli,workingDir,cols:80,rows:24,extraArgs:mode?.args??[],sessionName:sessionName||null});
      await invoke("add_dir_history",{dir:workingDir}); await refresh();
      setShowCreate(false); setActiveId(sid);
    } catch(e){ setError(String(e)); } finally { setLoading(false); }
  };

  const handleKill = async (sid:string) => { await invoke("kill_session",{sessionId:sid}); await refresh(); if(activeId===sid) setActiveId(null); };
  const handleRename = async (sid:string) => { await invoke("rename_session",{sessionId:sid,newName:renameName}); setRenameId(null); await refresh(); };
  const startLanHost = async () => {
    setLanError("");
    setConnectionNotice("");
    try {
      if (clientMode !== "lan_server") await switchClientMode("lan_server");
      const info = await invoke<LanHostInfo>("start_lan_host", { bindAddr:"0.0.0.0:4317", accessCode:lanAccessCode||null });
      setLanHost(info);
      if (info.access_code) setLanAccessCode(info.access_code);
    } catch(e) { setLanError(String(e)); }
  };
  const stopLanHost = async () => {
    setLanError("");
    setConnectionNotice("");
    try { setLanHost(await invoke<LanHostInfo>("stop_lan_host")); setLanSessions([]); setActiveLan(null); } catch(e) { setLanError(String(e)); }
  };
  const connectLanClient = async () => {
    setLanError("");
    setConnectionNotice("");
    try {
      if (clientMode !== "lan_controlled") await switchClientMode("lan_controlled");
      setLanClient(await invoke<LanClientInfo>("connect_lan_client",{serverUrl:lanServerUrl,accessCode:lanAccessCode,clientName:lanClientName||null}));
    } catch(e) { setLanError(String(e)); }
  };
  const disconnectLanClient = async () => {
    setLanError("");
    setConnectionNotice("");
    try { setLanClient(await invoke<LanClientInfo>("disconnect_lan_client")); } catch(e) { setLanError(String(e)); }
  };
  const switchClientMode = async (mode: ClientMode) => {
    if (mode === clientMode) return;
    setLanError("");
    setRemoteControlError("");
    setConnectionNotice("");
    setShowLogin(false);
    setShowModeSettings(false);
    setActiveLan(null);
    try {
      if (mode !== "lan_server" && lanHost.status === "running") {
        setLanHost(await invoke<LanHostInfo>("stop_lan_host"));
        setLanSessions([]);
      }
      if (mode !== "lan_controlled" && lanClient.status !== "disconnected") {
        setLanClient(await invoke<LanClientInfo>("disconnect_lan_client"));
      }
      if (mode !== "remote_controlled" && remote.status !== "Disconnected") {
        await remote.disconnect();
      }
      if (mode !== "remote_controller") {
        remoteControlWsRef.current?.close();
        setRemoteControlConnected(false);
        setRemoteSessions([]);
        setActiveRemote(null);
      }
    } catch (e) {
      setLanError(String(e));
    } finally {
      setClientMode(mode);
    }
  };
  const toggleRemoteControlled = async (enabled: boolean) => {
    setConnectionNotice("");
    if (enabled) {
      await switchClientMode("remote_controlled");
      await remote.connect();
    } else {
      await remote.disconnect();
    }
  };
  const openLanSession = (s:LanSessionInfo) => {
    setActiveId(null);
    setActiveRemote(null);
    setActiveLan(s);
  };
  const openLocalSession = (sid:string) => {
    setActiveLan(null);
    setActiveRemote(null);
    setActiveId(sid);
  };
  const openRemoteSession = (s:RemoteSessionInfo) => {
    setActiveId(null);
    setActiveLan(null);
    setActiveRemote(s);
  };
  const refreshRemoteSessions = () => {
    if (!selectedRemoteDevice || !remoteControlConnected) return;
    const requestId = `remote-session-list:${Date.now()}`;
    remoteSessionListReqRef.current = requestId;
    sendRemoteCommand(selectedRemoteDevice, "session/list", {}, requestId);
  };
  const handleLogin = async () => {
    setLoginErr("");
    try {
      const ep = isRegister?"/api/auth/register":"/api/auth/login";
      const resp = await fetch(`${loginForm.server}${ep}`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({username:loginForm.user,password:loginForm.pass})});
      const data = await resp.json();
      if(!resp.ok){ setLoginErr(data.message||"请求失败"); return; }
      await invoke("save_token",{token:data.token}); await invoke("save_server_url",{url:loginForm.server});
      await invoke("save_username",{username:data.user.username}); setUsername(data.user.username);
      setHasRemote(true); setShowLogin(false);
      if (clientMode === "remote_controller") refreshRemoteDevices();
    } catch { setLoginErr("无法连接服务器"); }
  };

  const handleLogout = async () => {
    try { await invoke("stop_remote_connection"); } catch {}
    remoteControlWsRef.current?.close();
    await invoke("clear_token");
    setHasRemote(false); setUsername(""); setDeviceName(deviceId.slice(0,8));
    setRemoteDevices([]); setRemoteSessions([]); setActiveRemote(null); setRemoteControlConnected(false);
    setRemoteControlError(""); setConnectionNotice("");
  };

  const handleDeviceRename = async () => {
    const name = deviceNameInput.trim();
    if (!name || !deviceId) return;
    try {
      await invoke("rename_device", { deviceId, newName: name });
      setDeviceName(name); setEditDeviceName(false);
    } catch (e: any) { setLoginErr(e?.toString()||"重命名失败"); }
  };

  const modeStatusText = () => {
    if (clientMode === "offline") return "仅使用本机 CLI 会话";
    if (clientMode === "lan_server") {
      return lanHost.status === "running"
        ? `主控运行中 · ${lanHost.bind_addr || "0.0.0.0:4317"} · ${lanHost.peers.length} 台被控端`
        : "主控未开启";
    }
    if (clientMode === "lan_controlled") {
      if (lanClient.status === "connected") return `已接入 ${lanClient.server_url || lanServerUrl}`;
      if (lanClient.status === "connecting") return "正在连接局域网主控";
      return "被控未开启";
    }
    if (clientMode === "remote_controlled") return `联网被控 · ${remote.status}`;
    return remoteControlConnected
      ? `远程控制端已连接 · ${remoteSessions.length} 个会话`
      : "远程控制端未连接";
  };

  const statusTone =
    connectionNotice || lanError || remoteControlError ? "warn" :
    clientMode === "offline" ? "idle" :
    (clientMode === "lan_server" && lanHost.status === "running") ||
    (clientMode === "lan_controlled" && lanClient.status === "connected") ||
    (clientMode === "remote_controlled" && remote.status === "Connected") ||
    (clientMode === "remote_controller" && remoteControlConnected) ? "ok" :
    "idle";

  return (
    <div className="dash">
      {/* ====== 左侧栏 ====== */}
      <aside className="side">
        <div className="side-top">
          <img className="brand-logo" src="/logo.svg" alt="" />
          <h1 className="logo">CLI Remote</h1>
        </div>

        {/* 活跃会话 */}
        <div className="sess-list">
          <div className="sec-title">活跃会话 ({sessions.length})</div>
          {sessions.map(s=>(
            <div key={s.id} className={`sess-item ${s.id===activeId&&!activeLan?"active":""}`} onClick={()=>openLocalSession(s.id)}>
              <div className="sess-body">
                {renameId===s.id ? (
                  <input className="rename-inp" value={renameName} onChange={e=>setRenameName(e.target.value)} onBlur={()=>handleRename(s.id)} onKeyDown={e=>{if(e.key==="Enter") handleRename(s.id);}} onClick={e=>e.stopPropagation()} autoFocus />
                ) : (
                  <span className="sess-name" onDoubleClick={e=>{e.stopPropagation();setRenameId(s.id);setRenameName(s.name);}}>{s.name||CLI_LABELS[s.cli_type]}</span>
                )}
                <span className="sess-path">{CLI_LABELS[s.cli_type]||s.cli_type} · {s.working_dir.split("\\").pop()} · {statusText(s)}</span>
              </div>
              <button className="sess-clone" onClick={e=>{e.stopPropagation();setShowCreate({cliType:s.cli_type,workingDir:s.working_dir});}} title="基于此新建">+</button>
              <button className="sess-kill" onClick={e=>{e.stopPropagation();handleKill(s.id);}}>⏻</button>
            </div>
          ))}
        </div>

        {clientMode==="lan_server" && (
          <div className="lan-list">
            <div className="sec-title">局域网控制 ({lanSessions.length})</div>
            {lanSessions.map(s=>(
              <div key={`${s.peer_id}:${s.id}`} className={`sess-item ${activeLan?.peer_id===s.peer_id&&activeLan?.id===s.id?"active":""}`} onClick={()=>openLanSession(s)}>
                <div className="sess-body">
                  <span className="sess-name">{s.peer_name} · {s.name||CLI_LABELS[s.cli_type]}</span>
                  <span className="sess-path">{CLI_LABELS[s.cli_type]||s.cli_type} · {s.working_dir.split("\\").pop()} · {statusText(s)}</span>
                </div>
              </div>
            ))}
          </div>
        )}

        {clientMode==="remote_controller" && (
          <div className="lan-list remote-control-list">
            <div className="sec-title">远程设备 ({remoteDevices.length})</div>
            {remoteDevices.map(d=>(
              <div key={d.device_id} className={`sess-item ${selectedRemoteDevice===d.device_id?"active":""}`} onClick={()=>{setSelectedRemoteDevice(d.device_id);setActiveRemote(null);}}>
                <div className="sess-body">
                  <span className="sess-name">{d.device_name}</span>
                  <span className="sess-path">{d.online?"在线":"离线"} · {d.device_id.slice(0,12)}</span>
                </div>
              </div>
            ))}
            <div className="sec-title">远程会话 ({remoteSessions.length})</div>
            {remoteSessions.map(s=>(
              <div key={`${s.device_id}:${s.id}`} className={`sess-item ${activeRemote?.device_id===s.device_id&&activeRemote?.id===s.id?"active":""}`} onClick={()=>openRemoteSession(s)}>
                <div className="sess-body">
                  <span className="sess-name">{s.device_name} · {s.name||CLI_LABELS[s.cli_type]}</span>
                  <span className="sess-path">{CLI_LABELS[s.cli_type]||s.cli_type} · {s.working_dir.split("\\").pop()} · {statusText(s)}</span>
                </div>
              </div>
            ))}
          </div>
        )}

        {/* 文件夹/目录 */}
        <div className="dir-list">
          <div className="sec-title">文件夹</div>
          {dirHistory.map(dir=>(
            <div key={dir} className="dir-item" onClick={()=>openHistoryModal(dir)}>
              <span className="dir-click">
                <span className="dir-name">{dir.split("\\").pop()||dir}</span>
              </span>
              <button className="dir-new-btn" onClick={e=>{e.stopPropagation();setShowCreate({workingDir:dir});}} title="新建会话">+</button>
              <button className="dir-rm-btn" onClick={e=>{e.stopPropagation();handleRemoveDir(dir);}} title="移除">✕</button>
            </div>
          ))}
        </div>

        <div className="side-bot">
          <div className={`resource-card ${resourceExpanded ? "expanded" : ""}`} onClick={()=>setResourceExpanded(v=>!v)} title="点击查看资源明细">
            <div className="resource-summary">
              <span>总占用</span>
              <b>{fmtMem(resources?.process_memory_bytes)}</b>
              <small>{resources?.sessions.length || 0} 会话</small>
              <span className="resource-chevron">{resourceExpanded ? "⌃" : "⌄"}</span>
            </div>
            {resourceExpanded && (
              <div className="resource-detail">
                <div className="resource-row"><span>WebView + 主进程</span><b>{fmtMem(resources?.webview_memory_bytes)}</b></div>
                <div className="resource-row"><span>进程合计</span><b>{fmtMem(resources?.process_memory_bytes)}</b></div>
                <div className="resource-row"><span>会话合计</span><b>{fmtMem(resources?.sessions_memory_bytes)}</b></div>
                {activeResource && (
                  <div className="resource-row resource-active"><span>当前会话</span><b>{fmtMem(activeResource.memory_bytes + activeResource.output_buffer_bytes)}</b></div>
                )}
                {!!resources?.sessions.length && (
                  <div className="resource-sessions">
                    {resources.sessions.slice(0,4).map(s=>(
                      <div key={s.id} className="resource-session" title={`${s.name} · PID ${s.pid}`}>
                        <span>{CLI_LABELS[s.cli_type]||s.cli_type}</span>
                        <b>{fmtMem(s.memory_bytes + s.output_buffer_bytes)}</b>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
          {/* 设备名称 + 设备ID */}
          {deviceId && (
            <div className="device-id-bar">
              {editDeviceName ? (
                <div className="dev-name-edit">
                  <input value={deviceNameInput} onChange={e=>setDeviceNameInput(e.target.value)}
                    onKeyDown={e=>{if(e.key==="Enter")handleDeviceRename();if(e.key==="Escape")setEditDeviceName(false);}}
                    autoFocus className="dev-name-inp" placeholder="设备名称" />
                  <button onClick={handleDeviceRename} className="dev-name-ok">✓</button>
                  <button onClick={()=>setEditDeviceName(false)} className="dev-name-cancel">✕</button>
                </div>
              ) : (
                <div className="dev-name-display" title="点击复制设备ID" onClick={async()=>{await navigator.clipboard.writeText(deviceId);}}>
                  <span className="dev-label">{deviceName}</span>
                  <button className="dev-edit-btn" onClick={e=>{e.stopPropagation();setDeviceNameInput(deviceName);setEditDeviceName(true);}} title="重命名">✎</button>
                </div>
              )}
              <span className="dev-val" title={deviceId}>{deviceId.slice(0,16)}...</span>
            </div>
          )}
        </div>
      </aside>

      {/* ====== 右侧 ====== */}
      <main className="main">
        <nav className="top-nav">
          <div className="nav-left">
            <button className="nav-tab" onClick={()=>setShowCreate({})}>新建会话</button>
            <select className="mode-select" value={clientMode} onChange={e=>switchClientMode(e.target.value as ClientMode)}>
              {(Object.keys(MODE_LABELS) as ClientMode[]).map(mode=><option key={mode} value={mode}>{MODE_LABELS[mode]}</option>)}
            </select>
            {clientMode !== "offline" && <button className="nav-tab" onClick={()=>setShowModeSettings(true)}>模式设置</button>}
          </div>
          <div className="nav-right">
            {(clientMode==="remote_controlled" || clientMode==="remote_controller") && (
              !hasRemote ? (
                <button onClick={()=>setShowLogin(true)} className="nav-login">远程登录</button>
              ) : (
                <div className="nav-user">
                  <span className="nav-user-name">{username || "已登录"}</span>
                  <button onClick={handleLogout} className="nav-logout">退出登录</button>
                </div>
              )
            )}
          </div>
        </nav>
        <div className={`mode-status ${statusTone}`}>
          <span className="status-dot" />
          <span className="mode-name">{MODE_LABELS[clientMode]}</span>
          <span className="mode-detail">{modeStatusText()}</span>
          {(connectionNotice || lanError || remoteControlError) && (
            <span className="connection-notice">{connectionNotice || lanError || remoteControlError}</span>
          )}
        </div>
        {activeLan ? (
          <div className="term-panel">
            <div className="term-topbar">
              <span className="term-title">{activeLan.peer_name} — {activeLan.name||CLI_LABELS[activeLan.cli_type]} — {activeLan.working_dir.split("\\").pop()}</span>
              <span className="term-remote">LAN</span>
            </div>
            <div className="term-wrap" ref={termContainerRef} />
          </div>
        ) : activeRemote ? (
          <div className="term-panel">
            <div className="term-topbar">
              <span className="term-title">{activeRemote.device_name} — {activeRemote.name||CLI_LABELS[activeRemote.cli_type]} — {activeRemote.working_dir.split("\\").pop()}</span>
              <span className="term-remote">REMOTE</span>
            </div>
            <div className="term-wrap" ref={termContainerRef} />
          </div>
        ) : activeSession ? (
          <div className="term-panel">
            <div className="term-topbar">
              <span className="term-title">{activeSession.name||CLI_LABELS[activeSession.cli_type]} — {activeSession.working_dir.split("\\").pop()}</span>
              <button className="term-kill" onClick={()=>handleKill(activeSession.id)}>⏻ 终止</button>
            </div>
            <div className="term-wrap" ref={termContainerRef} />
          </div>
        ) : (
          <div className="hero"><h2>选择 CLI 或文件夹开始</h2>
            <div className="cards">{cliConfigs.map(cfg=>{const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";
              return <button key={k} className="card" onClick={()=>{setSelectedCli(k);setShowCreate({});}}><span className="card-name">{CLI_LABELS[k]}</span></button>;})}</div>
          </div>
        )}
      </main>

      {/* ====== 新建弹窗 ====== */}
      {showCreate !== false && (
        <div className="md-overlay" onClick={()=>setShowCreate(false)}>
          <div className="md" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>新建会话</h3><button className="md-close" onClick={()=>setShowCreate(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld"><label>CLI 类型</label><select value={selectedCli} onChange={e=>setSelectedCli(e.target.value)}>{cliConfigs.map(cfg=>{const k=cfg.executable.includes("claude")?"claude":cfg.executable.includes("codex")?"codex":cfg.executable.includes("gemini")?"gemini":"shell";return <option key={k} value={k}>{CLI_LABELS[k]}</option>;})}</select></div>
              {(selectedCli==="claude"||selectedCli==="codex") && permModes.length>0 && <div className="fld"><label>权限模式</label><select value={selectedPerm} onChange={e=>setSelectedPerm(e.target.value)}>{permModes.map(m=><option key={m.id} value={m.id}>{m.label} — {m.description}</option>)}</select></div>}
              <div className="fld"><label>会话名称</label><input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder="可选" /></div>
              <div className="fld"><label>工作目录</label><div className="dir-inp"><input value={workingDir} onChange={e=>setWorkingDir(e.target.value)} placeholder="选择目录..." list="dirs" /><datalist id="dirs">{dirHistory.map(d=><option key={d} value={d} />)}</datalist><button onClick={handlePickDir} className="btn-browse-sm">浏览</button></div>
                <div className="chips">{dirHistory.slice(0,5).map(d=><button key={d} onClick={()=>setWorkingDir(d)} className="chip">{d.split("\\").pop()||d}</button>)}</div></div>
              {error && <div className="err">{error}</div>}
            </div>
            <div className="md-foot"><button onClick={()=>setShowCreate(false)} className="btn-cancel">取消</button><button onClick={handleCreate} disabled={loading||!workingDir.trim()} className="btn-confirm">{loading?"创建中...":"启动"}</button></div>
          </div>
        </div>
      )}

      {/* ====== 模式设置弹窗 ====== */}
      {showModeSettings && clientMode !== "offline" && (
        <div className="md-overlay" onClick={()=>setShowModeSettings(false)}>
          <div className="md md-wide" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>{MODE_LABELS[clientMode]}设置</h3><button className="md-close" onClick={()=>setShowModeSettings(false)}>✕</button></div>
            <div className="md-body">
              {clientMode === "lan_server" && (
                <>
                  <div className="mode-setting-grid">
                    <div className="setting-stat"><span>主控服务</span><b>{lanHost.status === "running" ? "运行中" : "未开启"}</b></div>
                    <div className="setting-stat"><span>监听地址</span><b>{lanHost.bind_addr || "0.0.0.0:4317"}</b></div>
                    <div className="setting-stat"><span>被控终端</span><b>{lanHost.peers.length}</b></div>
                  </div>
                  <div className="fld"><label>访问码</label><input value={lanAccessCode} onChange={e=>setLanAccessCode(e.target.value)} placeholder="留空自动生成" /></div>
                  {lanHost.access_code && <div className="setting-code"><span>当前访问码</span><code>{lanHost.access_code}</code></div>}
                  {lanHost.peers.length > 0 && (
                    <div className="setting-list">
                      {lanHost.peers.map(peer=>(
                        <div className="setting-list-row" key={peer.id}>
                          <span>{peer.name}</span>
                          <small>{peer.addr}</small>
                        </div>
                      ))}
                    </div>
                  )}
                  {lanError && <div className="err">{lanError}</div>}
                </>
              )}

              {clientMode === "lan_controlled" && (
                <>
                  <div className="mode-setting-grid">
                    <div className="setting-stat"><span>被控状态</span><b>{lanClient.status === "connected" ? "已连接" : lanClient.status === "connecting" ? "连接中" : "未开启"}</b></div>
                    <div className="setting-stat"><span>主控地址</span><b>{lanClient.server_url || lanServerUrl}</b></div>
                  </div>
                  <div className="fld"><label>主控地址</label><input value={lanServerUrl} onChange={e=>setLanServerUrl(e.target.value)} placeholder="主控IP:4317" /></div>
                  <div className="fld"><label>访问码</label><input value={lanAccessCode} onChange={e=>setLanAccessCode(e.target.value)} placeholder="访问码" /></div>
                  <div className="fld"><label>本机名称</label><input value={lanClientName} onChange={e=>setLanClientName(e.target.value)} placeholder={lanClient.client_name || "Desktop"} /></div>
                  {connectionNotice && <div className="err">{connectionNotice}</div>}
                  {lanError && <div className="err">{lanError}</div>}
                </>
              )}

              {clientMode === "remote_controlled" && (
                <>
                  <div className="mode-setting-grid">
                    <div className="setting-stat"><span>账号</span><b>{hasRemote ? (username || "已登录") : "未登录"}</b></div>
                    <div className="setting-stat"><span>被控连接</span><b>{remote.status}</b></div>
                    <div className="setting-stat"><span>设备</span><b>{deviceName}</b></div>
                  </div>
                  {!hasRemote ? (
                    <button className="btn-confirm mode-action" onClick={()=>setShowLogin(true)}>远程登录</button>
                  ) : (
                    <label className={`control-switch modal-switch ${remote.status === "Connected" ? "on" : remote.status === "Connecting" || remote.status === "Reconnecting" ? "pending" : ""}`}>
                      <input
                        type="checkbox"
                        checked={remote.status === "Connected"}
                        disabled={remote.loading || remote.status === "Connecting" || remote.status === "Reconnecting"}
                        onChange={e=>{ toggleRemoteControlled(e.target.checked); }}
                      />
                      <span className="switch-track"><span className="switch-thumb" /></span>
                      <span className="switch-label">{remote.status === "Connected" ? "关闭联网被控" : "开启联网被控"}</span>
                    </label>
                  )}
                  {connectionNotice && <div className="err">{connectionNotice}</div>}
                </>
              )}

              {clientMode === "remote_controller" && (
                <>
                  <div className="mode-setting-grid">
                    <div className="setting-stat"><span>账号</span><b>{hasRemote ? (username || "已登录") : "未登录"}</b></div>
                    <div className="setting-stat"><span>控制连接</span><b>{remoteControlConnected ? "已连接" : "未连接"}</b></div>
                    <div className="setting-stat"><span>远程会话</span><b>{remoteSessions.length}</b></div>
                  </div>
                  {!hasRemote ? (
                    <button className="btn-confirm mode-action" onClick={()=>setShowLogin(true)}>远程登录</button>
                  ) : (
                    <div className="fld">
                      <label>目标设备</label>
                      <select value={selectedRemoteDevice} onChange={e=>{setSelectedRemoteDevice(e.target.value);setActiveRemote(null);}}>
                        <option value="">选择设备</option>
                        {remoteDevices.map(d=><option key={d.device_id} value={d.device_id}>{d.device_name} · {d.online?"在线":"离线"}</option>)}
                      </select>
                    </div>
                  )}
                  <div className="setting-actions">
                    <button className="btn-cancel" onClick={refreshRemoteDevices} disabled={!hasRemote}>刷新设备</button>
                    <button className="btn-confirm" onClick={refreshRemoteSessions} disabled={!hasRemote || !remoteControlConnected || !selectedRemoteDevice}>刷新会话</button>
                  </div>
                  {connectionNotice && <div className="err">{connectionNotice}</div>}
                  {remoteControlError && <div className="err">{remoteControlError}</div>}
                </>
              )}
            </div>
            {(clientMode === "lan_server" || clientMode === "lan_controlled") && (
              <div className="md-foot">
                <button onClick={()=>setShowModeSettings(false)} className="btn-cancel">关闭</button>
                {clientMode === "lan_server" && (
                  <button className="btn-confirm" onClick={lanHost.status==="running"?stopLanHost:startLanHost}>{lanHost.status==="running"?"关闭LAN主控":"开启LAN主控"}</button>
                )}
                {clientMode === "lan_controlled" && (
                  <button className="btn-confirm" onClick={lanClient.status==="connected"?disconnectLanClient:connectLanClient} disabled={lanClient.status==="connecting"}>{lanClient.status==="connected"?"关闭被控":"开启被控"}</button>
                )}
              </div>
            )}
            {(clientMode === "remote_controlled" || clientMode === "remote_controller") && (
              <div className="md-foot"><button onClick={()=>setShowModeSettings(false)} className="btn-cancel">关闭</button></div>
            )}
          </div>
        </div>
      )}

      {/* ====== 登录弹窗 ====== */}
      {/* ====== 历史会话弹窗 ====== */}
      {showHistoryModal && (
        <div className="md-overlay" onClick={()=>setShowHistoryModal(false)}>
          <div className="md md-wide" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>从历史会话恢复</h3><button className="md-close" onClick={()=>setShowHistoryModal(false)}>✕</button></div>
            <div className="md-body">
              <div className="hist-dir-line"><span>目录</span><span title={historyModalDir}>{historyModalDir}</span></div>
              <div className="fld">
                <label>CLI 类型</label>
                <select value={historyModalCli} onChange={e=>handleHistoryCliChange(e.target.value)}>
                  {HISTORY_CLIS.map(k=><option key={k} value={k}>{CLI_LABELS[k]}</option>)}
                </select>
              </div>
              {historyError && <div className="err">{historyError}</div>}
              {historyLoading && <div className="dir-empty">正在读取历史记录...</div>}
              {!historyLoading && historyModalSessions.length===0 && <div className="dir-empty">没有找到该 CLI 类型的历史记录</div>}
              {historyModalSessions.map(ds=>(
                <div key={ds.id} className="hist-modal-item" onClick={async()=>{ await resumeSession(historyModalDir,historyModalCli,ds); setShowHistoryModal(false); }}>
                  <span className="hist-m-time">{ds.modified}</span>
                  <span className="hist-m-sum">{ds.summary||ds.id}</span>
                  <span className="hist-m-id">{ds.id.slice(0,8)}</span>
                  <button className="hist-m-new" onClick={e=>{e.stopPropagation();setShowHistoryModal(false);setShowCreate({cliType:historyModalCli,workingDir:historyModalDir});}}>新建</button>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}

      {showLogin && (clientMode==="remote_controlled" || clientMode==="remote_controller") && (
        <div className="md-overlay" onClick={()=>setShowLogin(false)}>
          <div className="md md-sm" onClick={e=>e.stopPropagation()}>
            <div className="md-head"><h3>{isRegister?"注册":"登录"}</h3><button className="md-close" onClick={()=>setShowLogin(false)}>✕</button></div>
            <div className="md-body">
              <div className="fld"><label>服务器</label><input value={loginForm.server} onChange={e=>setLoginForm({...loginForm,server:e.target.value})} /></div>
              <div className="fld"><label>用户名</label><input value={loginForm.user} onChange={e=>setLoginForm({...loginForm,user:e.target.value})} /></div>
              <div className="fld"><label>密码</label><input type="password" value={loginForm.pass} onChange={e=>setLoginForm({...loginForm,pass:e.target.value})} /></div>
              {loginErr && <div className="err">{loginErr}</div>}
            </div>
            <div className="md-foot"><button className="btn-cancel" onClick={()=>{setIsRegister(!isRegister);setLoginErr("");}}>{isRegister?"已有账号？登录":"注册"}</button><button onClick={handleLogin} className="btn-confirm">{isRegister?"注册":"登录"}</button></div>
          </div>
        </div>
      )}
    </div>
  );
}
