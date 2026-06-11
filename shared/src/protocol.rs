//! 外层 WebSocket 消息类型定义
//!
//! 所有通过 WebSocket 发送的消息均包含 `type` 字段，
//! 用于区分消息的顶层语义（心跳、注册、指令、响应、事件）。
//!
//! # 协议规范（对应设计.txt 第 7.1-7.4 节）
//!
//! | type        | 方向                    | 说明                          |
//! |-------------|------------------------|-------------------------------|
//! | ping        | C→S                    | 客户端发送心跳                    |
//! | pong        | S→C                    | 服务器心跳回应                    |
//! | register    | C→S                    | 设备/App 首次连接时注册身份          |
//! | registered  | S→C                    | 服务器确认注册成功                 |
//! | command     | App→S / S→Device       | 转发指令                        |
//! | response    | Device→S / S→App       | 指令执行结果                      |
//! | event       | Device→S / S→App       | 实时输出或状态变更事件               |
//! | subscribe   | App→S                  | App 订阅某个设备的输出              |
//! | error       | S→C                    | 服务器返回的错误消息                |

use serde::{Deserialize, Serialize};

use crate::rpc::{JsonRpcRequest, JsonRpcResponse};

/// 外层 WebSocket 消息的顶层枚举。
///
/// 使用 serde 的 `tag` 模式序列化，JSON 中 `type` 字段决定具体变体。
///
/// # 示例
///
/// ```json
/// // 心跳
/// {"type":"ping"}
///
/// // 指令
/// {"type":"command","target_device":"dev-1","request_id":"req-1","payload":{...}}
///
/// // 事件
/// {"type":"event","event":"stdout","session_id":"sess-1","data":"hello\n"}
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum OuterMessage {
    /// 客户端→服务器 心跳请求
    #[serde(rename = "ping")]
    Ping,

    /// 服务器→客户端 心跳回应
    #[serde(rename = "pong")]
    Pong,

    /// 客户端→服务器 注册身份
    #[serde(rename = "register")]
    Register { device_id: String, token: String },

    /// 服务器→客户端 注册成功确认
    #[serde(rename = "registered")]
    Registered { status: String },

    /// App→服务器→设备 控制指令转发
    #[serde(rename = "command")]
    Command {
        target_device: String,
        request_id: String,
        #[serde(flatten)]
        payload: JsonRpcRequest,
    },

    /// 设备→服务器→App 指令执行结果
    #[serde(rename = "response")]
    Response {
        request_id: String,
        payload: JsonRpcResponse,
    },

    /// 设备→服务器→App 实时输出或状态事件
    #[serde(rename = "event")]
    Event {
        #[serde(rename = "event")]
        event_kind: String,
        session_id: String,
        data: String,
    },

    /// App→服务器 订阅某个设备的输出
    #[serde(rename = "subscribe")]
    Subscribe { device_id: String },

    /// App→服务器 取消订阅
    #[serde(rename = "unsubscribe")]
    Unsubscribe { device_id: String },

    /// 服务器→任意客户端 错误消息
    #[serde(rename = "error")]
    Error { code: String, message: String },
}

impl OuterMessage {
    /// 构造心跳消息
    pub fn ping() -> Self {
        OuterMessage::Ping
    }

    /// 构造心跳回应
    pub fn pong() -> Self {
        OuterMessage::Pong
    }

    /// 构造注册消息
    pub fn register(device_id: &str, token: &str) -> Self {
        OuterMessage::Register {
            device_id: device_id.to_string(),
            token: token.to_string(),
        }
    }

    /// 构造注册成功消息
    pub fn registered(status: &str) -> Self {
        OuterMessage::Registered {
            status: status.to_string(),
        }
    }

    /// 构造指令消息
    pub fn command(target_device: &str, request_id: &str, payload: JsonRpcRequest) -> Self {
        OuterMessage::Command {
            target_device: target_device.to_string(),
            request_id: request_id.to_string(),
            payload,
        }
    }

    /// 构造响应消息
    pub fn response(request_id: &str, payload: JsonRpcResponse) -> Self {
        OuterMessage::Response {
            request_id: request_id.to_string(),
            payload,
        }
    }

    /// 构造事件消息
    pub fn event(event_kind: &str, session_id: &str, data: &str) -> Self {
        OuterMessage::Event {
            event_kind: event_kind.to_string(),
            session_id: session_id.to_string(),
            data: data.to_string(),
        }
    }

    /// 构造错误消息
    pub fn error(code: &str, message: &str) -> Self {
        OuterMessage::Error {
            code: code.to_string(),
            message: message.to_string(),
        }
    }

    /// 从 JSON 字符串反序列化
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// 序列化为 JSON 字符串
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// 序列化为 JSON Value
    pub fn to_value(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::{JsonRpcRequest, JsonRpcResponse};

    // ==================== 序列化测试 ====================

    #[test]
    fn test_ping_serialization() {
        let msg = OuterMessage::ping();
        let json = msg.to_json().unwrap();
        assert_eq!(json, r#"{"type":"ping"}"#);

        let deserialized: OuterMessage = OuterMessage::from_json(&json).unwrap();
        assert_eq!(deserialized, msg);
    }

    #[test]
    fn test_pong_serialization() {
        let msg = OuterMessage::pong();
        let json = msg.to_json().unwrap();
        assert_eq!(json, r#"{"type":"pong"}"#);
    }

    #[test]
    fn test_register_serialization() {
        let msg = OuterMessage::register("device-123", "jwt-token-abc");
        let json = msg.to_json().unwrap();
        // 重新序列化验证往返
        let deserialized: OuterMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, msg);
    }

    #[test]
    fn test_registered_serialization() {
        let msg = OuterMessage::registered("ok");
        let deserialized: OuterMessage =
            serde_json::from_str(r#"{"type":"registered","status":"ok"}"#).unwrap();
        assert_eq!(deserialized, msg);
    }

    #[test]
    fn test_command_serialization() {
        let rpc_req = JsonRpcRequest {
            id: 1,
            method: "session/create".into(),
            params: Some(serde_json::json!({"cli_type": "claude"})),
        };
        let msg = OuterMessage::command("dev-1", "req-1", rpc_req);

        let json = msg.to_json().unwrap();
        let deserialized: OuterMessage = serde_json::from_str(&json).unwrap();

        match deserialized {
            OuterMessage::Command {
                target_device,
                request_id,
                payload,
                ..
            } => {
                assert_eq!(target_device, "dev-1");
                assert_eq!(request_id, "req-1");
                assert_eq!(payload.method, "session/create");
            }
            _ => panic!("Expected Command variant"),
        }
    }

    #[test]
    fn test_response_serialization() {
        let rpc_resp = JsonRpcResponse {
            id: 1,
            result: Some(serde_json::json!({"session_id": "sess-456"})),
            error: None,
        };
        let msg = OuterMessage::response("req-1", rpc_resp);

        let json = msg.to_json().unwrap();
        let deserialized: OuterMessage = serde_json::from_str(&json).unwrap();

        match deserialized {
            OuterMessage::Response {
                request_id,
                payload,
                ..
            } => {
                assert_eq!(request_id, "req-1");
                assert_eq!(payload.id, 1);
                assert!(payload.result.is_some());
            }
            _ => panic!("Expected Response variant"),
        }
    }

    #[test]
    fn test_event_serialization() {
        let msg = OuterMessage::event("stdout", "sess-123", "Hello World!\n");
        let json = msg.to_json().unwrap();

        // 验证 JSON 结构
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["type"], "event");
        assert_eq!(parsed["event"], "stdout");
        assert_eq!(parsed["session_id"], "sess-123");
        assert_eq!(parsed["data"], "Hello World!\n");

        // 往返测试
        let deserialized: OuterMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, msg);
    }

    #[test]
    fn test_error_serialization() {
        let msg = OuterMessage::error("AUTH_FAILED", "Invalid token");
        let json = msg.to_json().unwrap();

        let deserialized: OuterMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, msg);
    }

    #[test]
    fn test_subscribe_serialization() {
        let msg = OuterMessage::Subscribe {
            device_id: "dev-1".into(),
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains(r#""type":"subscribe""#));
        assert!(json.contains(r#""device_id":"dev-1""#));
    }

    #[test]
    fn test_event_with_stderr() {
        let msg = OuterMessage::event("stderr", "sess-1", "Error: not found\n");
        let json = msg.to_json().unwrap();

        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["event"], "stderr");
    }

    // ==================== 异常输入测试 ====================

    #[test]
    fn test_deserialize_unknown_type() {
        let json = r#"{"type":"unknown_message","data":"test"}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "未知 type 应该反序列化失败");
    }

    #[test]
    fn test_deserialize_missing_type() {
        let json = r#"{"data":"no type field"}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "缺少 type 字段应该失败");
    }

    #[test]
    fn test_deserialize_empty_json() {
        let json = r#"{}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "空 JSON 应该失败");
    }

    #[test]
    fn test_deserialize_malformed_json() {
        let json = r#"{invalid json!!!}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "畸形 JSON 应该失败");
    }

    #[test]
    fn test_deserialize_command_missing_target_device() {
        // 缺少 target_device 字段的指令
        let json = r#"{"type":"command","request_id":"req-1","method":"session/create","id":1}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "缺少 target_device 的指令应该失败");
    }

    #[test]
    fn test_deserialize_null_value() {
        let result: Result<OuterMessage, _> = serde_json::from_str("null");
        assert!(result.is_err(), "null 应该反序列化失败");
    }

    #[test]
    fn test_deserialize_nested_invalid() {
        let json = r#"{"type":"command","target_device":"dev-1","request_id":"req-1","id":"not_a_number","method":"test"}"#;
        let result: Result<OuterMessage, _> = serde_json::from_str(json);
        assert!(result.is_err(), "id 类型错误应该失败");
    }

    // ==================== 协议一致性测试 ====================

    #[test]
    fn test_protocol_registered_status_ok() {
        // 设计.txt 7.3: {"type":"registered","status":"ok"}
        let json = r#"{"type":"registered","status":"ok"}"#;
        let msg: OuterMessage = serde_json::from_str(json).unwrap();
        assert_eq!(
            msg,
            OuterMessage::Registered {
                status: "ok".into()
            }
        );
    }

    #[test]
    fn test_protocol_event_stdout() {
        // 设计.txt 7.4: {"type":"event","event":"stdout","session_id":"sess-123","data":"..."}
        let json = r#"{"type":"event","event":"stdout","session_id":"sess-123","data":"Compiling project...\n"}"#;
        let msg: OuterMessage = serde_json::from_str(json).unwrap();
        match msg {
            OuterMessage::Event {
                event_kind,
                session_id,
                data,
            } => {
                assert_eq!(event_kind, "stdout");
                assert_eq!(session_id, "sess-123");
                assert_eq!(data, "Compiling project...\n");
            }
            _ => panic!("Wrong variant"),
        }
    }

    #[test]
    fn test_protocol_register_message() {
        // 设计.txt 7.3: {"type":"register","device_id":"xxx","token":"jwt_token"}
        let msg = OuterMessage::register("device-abc", "eyJhbGciOiJIUzI1NiJ9.test");
        let json = msg.to_json().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["type"], "register");
        assert_eq!(parsed["device_id"], "device-abc");
        assert_eq!(parsed["token"], "eyJhbGciOiJIUzI1NiJ9.test");
    }

    #[test]
    fn test_protocol_command_structure() {
        // 设计.txt 4.4 指令格式
        let json = r#"{
            "type":"command",
            "target_device":"device-uuid",
            "request_id":"req-123",
            "id":1,
            "method":"session/create",
            "params":{"cli_type":"claude","working_dir":"/project"}
        }"#;
        let msg: OuterMessage = serde_json::from_str(json).unwrap();
        match msg {
            OuterMessage::Command {
                target_device,
                request_id,
                payload,
                ..
            } => {
                assert_eq!(target_device, "device-uuid");
                assert_eq!(request_id, "req-123");
                assert_eq!(payload.method, "session/create");
                assert_eq!(payload.params.unwrap()["cli_type"], "claude");
            }
            _ => panic!("Wrong variant"),
        }
    }

    // ==================== 双向转换测试 ====================

    #[test]
    fn test_roundtrip_all_messages() {
        let messages = vec![
            OuterMessage::Ping,
            OuterMessage::Pong,
            OuterMessage::register("d1", "t1"),
            OuterMessage::registered("ok"),
            OuterMessage::error("E001", "test error"),
            OuterMessage::Subscribe {
                device_id: "d1".into(),
            },
            OuterMessage::Unsubscribe {
                device_id: "d1".into(),
            },
            OuterMessage::event("stdout", "s1", "data"),
        ];

        for original in messages {
            let json = original.to_json().unwrap();
            let restored: OuterMessage = OuterMessage::from_json(&json).unwrap();
            assert_eq!(original, restored, "往返序列化失败: {}", json);
        }
    }
}
