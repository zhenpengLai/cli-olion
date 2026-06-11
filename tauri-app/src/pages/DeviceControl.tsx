import { useState, useEffect, useRef, useCallback } from "react";
import { useParams, useNavigate } from "react-router-dom";
import "./DeviceControl.css";

interface SessionInfo { id:string; name:string; cli_type:string; status:string; working_dir:string; created_at:string; }
interface DirSession { id:string; modified:string; summary:string; cli_type?:string; }
interface PermissionMode { id:string; label:string; args:string[]; }

function runtime(s: SessionInfo): string {
  try { const ms = Date.now() - new Date(s.created_at).getTime();
    const m = Math.floor(ms/60000); if (m<1) return "刚刚"; if (m<60) return `${m}分`;
    const h = Math.floor(m/60); return `${h}h${m%60}m`; } catch { return ""; } }
function statusText(s: SessionInfo): string {
  if (s.status==="running") return `● ${runtime(s)}`;
  return `○ ${runtime(s)}`; }

const CLI_ICONS: Record<string,string> = { claude:"🧠", codex:"💻", gemini:"💎", shell:"⬛" };
const CLI_LABELS: Record<string,string> = { claude:"Claude Code", codex:"Codex CLI", gemini:"Gemini CLI", shell:"Shell" };
const HISTORY_CLIS = ["claude", "codex"];
const PERMISSION_MODES: Record<string, PermissionMode[]> = {
  claude: [
    { id:"default", label:"默认", args:[] },
    { id:"bypass", label:"跳过权限检查", args:["--dangerously-skip-permissions"] },
    { id:"accept-edits", label:"自动接受编辑", args:["--permission-mode","acceptEdits"] },
    { id:"plan", label:"仅计划", args:["--permission-mode","plan"] },
  ],
  codex: [
    { id:"default", label:"默认", args:[] },
    { id:"workspace-write", label:"工作区写入", args:["--sandbox","workspace-write","--ask-for-approval","on-request"] },
    { id:"read-only", label:"只读沙盒", args:["--sandbox","read-only"] },
    { id:"never-ask", label:"不请求批准", args:["--ask-for-approval","never"] },
    { id:"danger-full-access", label:"全权限危险模式", args:["--dangerously-bypass-approvals-and-sandbox"] },
  ],
};

export default function DeviceControl() {
  const { deviceId } = useParams<{ deviceId: string }>();
  const navigate = useNavigate();
  const wsRef = useRef<WebSocket | null>(null);
  const historyRequestRef = useRef<string>("");
  const folderRequestRef = useRef<string>("");
  const createRequestRef = useRef<string>("");
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [folders, setFolders] = useState<string[]>([]);
  const [foldersLoading, setFoldersLoading] = useState(false);
  const [showHistoryModal, setShowHistoryModal] = useState(false);
  const [historyDir, setHistoryDir] = useState("");
  const [historyCli, setHistoryCli] = useState("claude");
  const [historySessions, setHistorySessions] = useState<DirSession[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [showCreate, setShowCreate] = useState(false);
  const [cliType, setCliType] = useState("claude");
  const [permissionMode, setPermissionMode] = useState("default");
  const [workDir, setWorkDir] = useState("");
  const [sessionName, setSessionName] = useState("");

  const serverUrl = localStorage.getItem("serverUrl")||"";
  const token = localStorage.getItem("token")||"";

  const send = useCallback((data:any) => {
    if (wsRef.current?.readyState===WebSocket.OPEN) wsRef.current.send(JSON.stringify(data));
  }, []);

  const sendRequest = useCallback((method:string, params?:any) => {
    const requestId = `r${Date.now()}${Math.floor(Math.random()*1000)}`;
    send({type:"command",target_device:deviceId||"",request_id:requestId,id:Date.now(),method,params:params||{}});
    return requestId;
  }, [send, deviceId]);

  const sendCmd = useCallback((method:string, params?:any) => {
    sendRequest(method, params);
  }, [sendRequest]);

  const mergeFolders = (base:string[], extra:string[]) => {
    const seen = new Set<string>();
    return [...base, ...extra].filter(dir => {
      if (!dir || seen.has(dir)) return false;
      seen.add(dir);
      return true;
    });
  };

  const requestFolderHistory = useCallback(() => {
    const requestId = sendRequest("dir/history");
    folderRequestRef.current = requestId;
    setFoldersLoading(true);
  }, [sendRequest]);

  // WebSocket connection
  useEffect(() => {
    if (!deviceId||!serverUrl||!token) return;
    const ws = new WebSocket(serverUrl.replace("https://","wss://").replace("http://","ws://")+`/ws/app?token=${token}`);
    wsRef.current = ws;
    ws.onopen = () => { sendCmd("session/list"); requestFolderHistory(); };
    ws.onmessage = (e) => {
      try {
        const m = JSON.parse(e.data);
        if (m.type==="response") {
          const r = m.payload?.result ?? m.result;
          const requestId = String(m.request_id ?? m.requestId ?? m.payload?.request_id ?? m.payload?.requestId ?? "");
          if (requestId && requestId===createRequestRef.current && r?.session_id) {
            createRequestRef.current = "";
            setShowCreate(false);
            setShowHistoryModal(false);
            sendCmd("session/list");
            requestFolderHistory();
            navigate(`/terminal/${deviceId}?sid=${r.session_id}`);
            return;
          }
          if (r && Array.isArray(r)) {
            const first = r.length > 0 ? (r[0] as any) : null;
            if (requestId && requestId===folderRequestRef.current) {
              const historyDirs = r.filter((dir:any)=>typeof dir==="string");
              setFolders(prev=>mergeFolders(historyDirs, prev));
              setFoldersLoading(false);
              return;
            }
            if (requestId && requestId===historyRequestRef.current) {
              setHistorySessions(r.map((d:any)=>({id:d.id,modified:d.modified,summary:d.summary,cli_type:d.cli_type})));
              setHistoryLoading(false);
              return;
            }
            // 区分 session/list (有 status 字段) 和 dir/sessions (有 modified/summary)
            // 空数组默认当作 session/list (比如没有活动会话)
            if (!first || "status" in first) {
              const list = r as any[];
              setSessions(list.map((s:any)=>({id:s.id,name:s.name||s.cli_type,cli_type:s.cli_type,status:s.status,working_dir:s.working_dir,created_at:s.created_at||""})));
              const dirs = [...new Set(list.map((s:any)=>s.working_dir).filter(Boolean))] as string[];
              setFolders(prev=>mergeFolders(prev, dirs));
            } else {
              setHistorySessions(r.map((d:any)=>({id:d.id,modified:d.modified,summary:d.summary,cli_type:d.cli_type})));
              setHistoryLoading(false);
            }
          }
        }
      } catch {}
    };
    return () => { ws.close(); };
  }, [deviceId, serverUrl, token, send, sendCmd, requestFolderHistory, navigate]);

  // Poll sessions every 3s
  useEffect(() => { const i=setInterval(()=>sendCmd("session/list"),3000); return ()=>clearInterval(i); }, [sendCmd]);

  const handleCreate = () => {
    const mode = (PERMISSION_MODES[cliType]||[]).find(m=>m.id===permissionMode);
    const isFullTerminal = cliType==="claude" || cliType==="codex";
    createRequestRef.current = sendRequest("session/create",{
      cli_type:cliType,
      working_dir:workDir||".",
      cols:isFullTerminal?120:80,
      rows:isFullTerminal?40:24,
      extra_args:mode?.args||[],
      session_name:sessionName||undefined,
    });
  };

  const requestHistorySessions = (dir:string, nextCli:string) => {
    const requestId = `ds${Date.now()}`;
    historyRequestRef.current = requestId;
    setHistoryLoading(true);
    setHistorySessions([]);
    send({type:"command",target_device:deviceId||"",request_id:requestId,id:Date.now(),method:"dir/sessions",params:{directory:dir,cli_type:nextCli}});
  };

  const openHistoryModal = (dir:string) => {
    setHistoryDir(dir);
    setHistoryCli("claude");
    setShowHistoryModal(true);
    requestHistorySessions(dir, "claude");
  };

  const handleHistoryCliChange = (nextCli:string) => {
    setHistoryCli(nextCli);
    if (historyDir) requestHistorySessions(historyDir, nextCli);
  };

  const resumeArgsForCli = (nextCli:string, sessionId:string) => {
    if (nextCli==="codex") return ["resume", sessionId];
    return ["--resume", sessionId];
  };

  const handleResume = (sessionId:string, dir:string, nextCli:string) => {
    createRequestRef.current = sendRequest("session/create",{cli_type:nextCli,working_dir:dir,cols:120,rows:40,extra_args:resumeArgsForCli(nextCli,sessionId),session_name:`Resume ${sessionId.slice(0,8)}`});
  };

  return (
    <div className="dc-page">
      <header className="dc-header">
        <button className="dc-back" onClick={()=>navigate("/devices")}>←</button>
        <span className="dc-title">{deviceId?.slice(0,12)}...</span>
        <button className="dc-add" onClick={()=>setShowCreate(!showCreate)}>+</button>
      </header>

      {showCreate && (
        <div className="dc-create-panel">
          <select value={cliType} onChange={e=>{setCliType(e.target.value);setPermissionMode("default");}}>
            <option value="claude">🧠 Claude</option><option value="codex">💻 Codex</option>
            <option value="gemini">💎 Gemini</option><option value="shell">⬛ Shell</option>
          </select>
          {(PERMISSION_MODES[cliType]?.length||0)>0 && (
            <select value={permissionMode} onChange={e=>setPermissionMode(e.target.value)}>
              {PERMISSION_MODES[cliType].map(m=><option key={m.id} value={m.id}>{m.label}</option>)}
            </select>
          )}
          <input value={sessionName} onChange={e=>setSessionName(e.target.value)} placeholder="名称" />
          <input value={workDir} onChange={e=>setWorkDir(e.target.value)} placeholder="目录" />
          <button onClick={handleCreate} className="dc-create-btn">启动</button>
        </div>
      )}

      <div className="dc-section">
        <div className="dc-sec-title">活动会话 ({sessions.length})</div>
        {sessions.map(s=>(
          <div key={s.id} className={`dc-sess ${s.status}`} onClick={()=>navigate(`/terminal/${deviceId}?sid=${s.id}`)}>
            <span>{CLI_ICONS[s.cli_type]||"?"}</span>
            <div className="dc-sess-info">
              <span className="dc-sess-name">{s.name||s.cli_type}</span>
              <span className="dc-sess-dir">{s.working_dir.split("\\").pop()}</span>
            </div>
            <span className="dc-sess-status">{statusText(s)}</span>
          </div>
        ))}
      </div>

      <div className="dc-section">
        <div className="dc-sec-row">
          <div className="dc-sec-title">文件夹</div>
          <button className="dc-refresh" onClick={requestFolderHistory} disabled={foldersLoading} title="刷新文件夹">↻</button>
        </div>
        {foldersLoading && folders.length===0 && <div className="dc-empty">正在读取文件夹...</div>}
        {!foldersLoading && folders.length===0 && <div className="dc-empty">暂无文件夹</div>}
        {folders.map(dir=>(
          <div key={dir} className="dc-dir" onClick={()=>openHistoryModal(dir)}>
            <span className="dc-dir-icon">📁</span>
            <span className="dc-dir-name">{dir.split("\\").pop()||dir}</span>
          </div>
        ))}
      </div>

      {showHistoryModal && (
        <div className="dc-modal-overlay" onClick={()=>setShowHistoryModal(false)}>
          <div className="dc-modal" onClick={e=>e.stopPropagation()}>
            <div className="dc-modal-head">
              <h3>从历史会话恢复</h3>
              <button onClick={()=>setShowHistoryModal(false)}>✕</button>
            </div>
            <div className="dc-history-dir"><span>📁</span><span title={historyDir}>{historyDir}</span></div>
            <select className="dc-history-select" value={historyCli} onChange={e=>handleHistoryCliChange(e.target.value)}>
              {HISTORY_CLIS.map(k=><option key={k} value={k}>{CLI_ICONS[k]} {CLI_LABELS[k]}</option>)}
            </select>
            {historyLoading && <div className="dc-empty">正在读取历史记录...</div>}
            {!historyLoading && historySessions.length===0 && <div className="dc-empty">没有找到该 CLI 类型的历史记录</div>}
            {!historyLoading && historySessions.map(ds=>(
              <div key={ds.id} className="dc-history-item" onClick={()=>handleResume(ds.id,historyDir,historyCli)}>
                <span className="dc-ds-time">{ds.modified}</span>
                <span className="dc-ds-text">{ds.summary||ds.id.slice(0,12)}</span>
                <span className="dc-ds-id">{ds.id.slice(0,8)}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
