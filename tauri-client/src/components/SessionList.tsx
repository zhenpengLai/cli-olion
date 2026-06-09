import "./SessionList.css";

interface SessionInfo {
  id: string;
  cli_type: string;
  status: string;
  working_dir: string;
  created_at: string;
  exit_code: number | null;
}

interface SessionListProps {
  sessions: SessionInfo[];
  onOpen: (id: string) => void;
  onKill: (id: string) => void;
}

const STATUS_LABELS: Record<string, string> = {
  running: "运行中",
  starting: "启动中",
  exited: "已退出",
  killed: "已终止",
  failed: "失败",
};

const CLI_LABELS: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
  gemini: "Gemini CLI",
  shell: "Local Shell",
};

export default function SessionList({
  sessions,
  onOpen,
  onKill,
}: SessionListProps) {
  if (sessions.length === 0) {
    return (
      <div className="session-list-empty">
        <p>暂无活跃会话</p>
        <p>请在上方创建一个新会话开始使用</p>
      </div>
    );
  }

  return (
    <div className="session-list">
      {sessions.map((session) => (
        <div key={session.id} className="session-card">
          <div className="session-info">
            <span className="session-cli-type">
              {CLI_LABELS[session.cli_type] || session.cli_type}
            </span>
            <span className={`session-status status-${session.status}`}>
              {STATUS_LABELS[session.status] || session.status}
            </span>
            <span className="session-dir" title={session.working_dir}>
              {session.working_dir}
            </span>
            <span className="session-id" title={session.id}>
              ID: {session.id.substring(0, 8)}...
            </span>
          </div>
          <div className="session-actions">
            {session.status === "running" && (
              <button
                className="btn-open"
                onClick={() => onOpen(session.id)}
              >
                打开终端
              </button>
            )}
            {(session.status === "running" || session.status === "starting") && (
              <button
                className="btn-kill"
                onClick={() => onKill(session.id)}
              >
                终止
              </button>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}
