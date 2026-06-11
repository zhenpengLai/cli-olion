import { Channel, invoke } from "@tauri-apps/api/core";
import type { Terminal } from "@xterm/xterm";

const FRAME_OUTPUT = 0x01;
const FRAME_EXIT = 0x02;

export async function attachLocalTerminalStream(sessionId: string, term: Terminal): Promise<() => void> {
  let streamId = "";
  let closed = false;
  const channel = new Channel<ArrayBuffer>((payload) => {
    if (closed) return;
    const frame = payload instanceof ArrayBuffer ? new Uint8Array(payload) : new Uint8Array(payload as ArrayBuffer);
    if (frame.length < 5) return;

    const frameType = frame[0];
    const dataLength =
      ((frame[1] << 24) >>> 0) |
      (frame[2] << 16) |
      (frame[3] << 8) |
      frame[4];
    const dataStart = 5;
    const dataEnd = dataStart + dataLength;
    if (dataEnd > frame.length) return;

    if (frameType === FRAME_OUTPUT) {
      term.write(frame.subarray(dataStart, dataEnd));
    } else if (frameType === FRAME_EXIT) {
      term.writeln("\n\x1b[90m[进程已退出]\x1b[0m");
    }
  });

  streamId = await invoke<string>("stream_session_output", { sessionId, onData: channel });
  if (closed) {
    invoke("stop_session_output_stream", { streamId }).catch(() => {});
  }

  return () => {
    closed = true;
    if (streamId) {
      invoke("stop_session_output_stream", { streamId }).catch(() => {});
    }
  };
}

export async function attachLanTerminalStream(peerId: string, sessionId: string, term: Terminal): Promise<() => void> {
  let streamId = "";
  let closed = false;
  const channel = new Channel<ArrayBuffer>((payload) => {
    if (closed) return;
    const frame = payload instanceof ArrayBuffer ? new Uint8Array(payload) : new Uint8Array(payload as ArrayBuffer);
    const data = decodeLanFrame(frame);
    if (data) term.write(data);
  });

  streamId = await invoke<string>("stream_lan_session_output", { peerId, sessionId, onData: channel });
  if (closed) {
    invoke("stop_lan_session_output_stream", { peerId, sessionId, streamId }).catch(() => {});
  }

  return () => {
    closed = true;
    if (streamId) {
      invoke("stop_lan_session_output_stream", { peerId, sessionId, streamId }).catch(() => {});
    }
  };
}

function decodeLanFrame(frame: Uint8Array): Uint8Array | null {
  if (frame.length < 13 || frame[0] !== FRAME_OUTPUT) return null;
  let offset = 1;
  const requestLength = readU32(frame, offset);
  offset += 4 + requestLength;
  if (offset + 4 > frame.length) return null;
  const sessionLength = readU32(frame, offset);
  offset += 4 + sessionLength;
  if (offset + 4 > frame.length) return null;
  const dataLength = readU32(frame, offset);
  offset += 4;
  if (offset + dataLength > frame.length) return null;
  return frame.subarray(offset, offset + dataLength);
}

function readU32(frame: Uint8Array, offset: number): number {
  return (
    ((frame[offset] << 24) >>> 0) |
    (frame[offset + 1] << 16) |
    (frame[offset + 2] << 8) |
    frame[offset + 3]
  );
}
