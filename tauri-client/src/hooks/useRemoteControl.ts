import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";

export type ConnectionStatus =
  | "Disconnected"
  | "Connecting"
  | "Connected"
  | "Reconnecting";

export function useRemoteControl() {
  const [status, setStatus] = useState<ConnectionStatus>("Disconnected");
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let unlisten: UnlistenFn | undefined;

    (async () => {
      try {
        unlisten = await listen<string>("remote-status-changed", (event) => {
          // Parse status string like "Disconnected" or "Connected"
          const s = event.payload;
          if (["Disconnected", "Connecting", "Connected", "Reconnecting"].includes(s)) {
            setStatus(s as ConnectionStatus);
          }
        });
      } catch {
        // Event system not ready (Tauri not initialized)
      }
    })();

    // Query current status
    invoke<string>("get_connection_status")
      .then((s) => {
        if (["Disconnected", "Connecting", "Connected", "Reconnecting"].includes(s)) {
          setStatus(s as ConnectionStatus);
        }
      })
      .catch(console.error);

    return () => {
      unlisten?.();
    };
  }, []);

  const connect = useCallback(async () => {
    setLoading(true);
    try {
      await invoke("start_remote_connection");
    } catch (e) {
      console.error("Failed to start remote connection:", e);
    } finally {
      setLoading(false);
    }
  }, []);

  const disconnect = useCallback(async () => {
    setLoading(true);
    try {
      await invoke("stop_remote_connection");
      setStatus("Disconnected");
    } catch (e) {
      console.error("Failed to stop remote connection:", e);
    } finally {
      setLoading(false);
    }
  }, []);

  return {
    status,
    loading,
    connect,
    disconnect,
    isConnected: status === "Connected",
    isReconnecting: status === "Reconnecting",
  };
}
