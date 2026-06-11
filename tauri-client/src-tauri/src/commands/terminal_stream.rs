use crate::CliState;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::ipc::Channel;
use tokio::sync::RwLock;

const TERMINAL_FRAME_OUTPUT: u8 = 0x01;
const TERMINAL_FRAME_EXIT: u8 = 0x02;

pub struct TerminalStreamState {
    streams: Arc<RwLock<HashMap<String, tokio::sync::watch::Sender<bool>>>>,
}

impl TerminalStreamState {
    pub fn new() -> Self {
        Self {
            streams: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

#[tauri::command]
pub async fn stream_session_output(
    cli_state: tauri::State<'_, CliState>,
    stream_state: tauri::State<'_, TerminalStreamState>,
    session_id: String,
    on_data: Channel<Vec<u8>>,
) -> Result<String, String> {
    let stream_id = uuid::Uuid::new_v4().to_string();
    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    stream_state
        .streams
        .write()
        .await
        .insert(stream_id.clone(), cancel_tx);

    let manager = cli_state.manager.clone();
    let streams = stream_state.streams.clone();
    let stream_for_cleanup = stream_id.clone();

    tauri::async_runtime::spawn(async move {
        let mut output_rx = manager.global_event_tx().subscribe();

        match manager.read_output(&session_id).await {
            Ok(history) if !history.is_empty() => {
                if on_data
                    .send(encode_terminal_frame(TERMINAL_FRAME_OUTPUT, &history))
                    .is_err()
                {
                    let _ = streams.write().await.remove(&stream_for_cleanup);
                    return;
                }
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!("terminal stream history failed for {}: {}", session_id, err);
                let _ = on_data.send(encode_terminal_frame(TERMINAL_FRAME_EXIT, &[]));
                let _ = streams.write().await.remove(&stream_for_cleanup);
                return;
            }
        }

        loop {
            tokio::select! {
                changed = cancel_rx.changed() => {
                    if changed.is_err() || *cancel_rx.borrow() {
                        break;
                    }
                }
                event = output_rx.recv() => {
                    match event {
                        Ok((sid, data, kind)) if sid == session_id && kind == TERMINAL_FRAME_OUTPUT => {
                            if on_data
                                .send(encode_terminal_frame(TERMINAL_FRAME_OUTPUT, &data))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Ok((sid, _data, kind)) if sid == session_id && kind == TERMINAL_FRAME_EXIT => {
                            let _ = on_data.send(encode_terminal_frame(TERMINAL_FRAME_EXIT, &[]));
                            break;
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }

        let _ = streams.write().await.remove(&stream_for_cleanup);
    });

    Ok(stream_id)
}

#[tauri::command]
pub async fn stop_session_output_stream(
    state: tauri::State<'_, TerminalStreamState>,
    stream_id: String,
) -> Result<(), String> {
    if let Some(cancel) = state.streams.write().await.remove(&stream_id) {
        let _ = cancel.send(true);
    }
    Ok(())
}

fn encode_terminal_frame(frame_type: u8, data: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(5 + data.len());
    frame.push(frame_type);
    frame.extend_from_slice(&(data.len() as u32).to_be_bytes());
    frame.extend_from_slice(data);
    frame
}
