//! 内层 JSON-RPC 2.0 协议定义
//!
//! JSON-RPC 2.0 规范用于 CLI 控制层的具体方法调用。
//! 内嵌在外层消息的 payload 字段中。
//!
//! # 支持的方法（设计.txt 第 7.2 节）
//!
//! | 方法               | 说明           | 参数                                       | 返回值                   |
//! |--------------------|---------------|-------------------------------------------|------------------------|
//! | session/create     | 创建新 CLI 会话  | cli_type, working_dir, cols, rows          | session_id             |
//! | session/kill       | 终止 CLI 会话   | session_id                                 | null                   |
//! | session/input      | 向会话发送输入   | session_id, data                           | null                   |
//! | session/list       | 列出所有会话     | 无                                         | [{id, cli_type, status}] |
//! | session/approval   | 批准/拒绝操作    | session_id, approved                        | null                   |
//! | session/resize     | 调整终端尺寸     | session_id, cols, rows                     | null                   |
//! | session/replay     | 二进制回放终端历史 | session_id                                | null                   |

use serde::{Deserialize, Serialize};

/// JSON-RPC 2.0 请求
///
/// 对应 JSON-RPC 规范中的 Request 对象。
/// `method` 和 `params` 被外层消息的 `type` 封装。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcRequest {
    /// 请求 ID，用于匹配响应
    pub id: u64,
    /// RPC 方法名（如 "session/create"）
    pub method: String,
    /// 方法参数（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

/// JSON-RPC 2.0 响应
///
/// 对应 JSON-RPC 规范中的 Response 对象。
/// `result` 和 `error` 互斥 —— 成功时 `result` 有值，失败时 `error` 有值。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcResponse {
    /// 对应的请求 ID
    pub id: u64,
    /// 成功时的返回值
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    /// 失败时的错误信息
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

/// JSON-RPC 2.0 错误对象
///
/// 遵循 JSON-RPC 2.0 标准错误码。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcError {
    /// 错误码（JSON-RPC 标准或自定义）
    pub code: i32,
    /// 错误描述
    pub message: String,
    /// 附加数据（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

// ==================== JSON-RPC 2.0 标准错误码 ====================

impl JsonRpcError {
    /// -32700: Parse error — 无效的 JSON
    pub const PARSE_ERROR: i32 = -32700;
    /// -32600: Invalid Request — 不是有效的 JSON-RPC 请求
    pub const INVALID_REQUEST: i32 = -32600;
    /// -32601: Method not found — 方法不存在
    pub const METHOD_NOT_FOUND: i32 = -32601;
    /// -32602: Invalid params — 参数无效
    pub const INVALID_PARAMS: i32 = -32602;
    /// -32603: Internal error — 内部错误
    pub const INTERNAL_ERROR: i32 = -32603;
    /// -32000 ~ -32099: Server error — 自定义服务端错误
    pub const SESSION_NOT_FOUND: i32 = -32001;
    /// CLI 进程启动失败
    pub const CLI_START_FAILED: i32 = -32002;
    /// 设备离线
    pub const DEVICE_OFFLINE: i32 = -32003;

    /// 构造"方法未找到"错误
    pub fn method_not_found(method: &str) -> Self {
        JsonRpcError {
            code: Self::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }
    }

    /// 构造"参数无效"错误
    pub fn invalid_params(detail: &str) -> Self {
        JsonRpcError {
            code: Self::INVALID_PARAMS,
            message: format!("Invalid params: {}", detail),
            data: None,
        }
    }

    /// 构造"内部错误"
    pub fn internal_error(detail: &str) -> Self {
        JsonRpcError {
            code: Self::INTERNAL_ERROR,
            message: format!("Internal error: {}", detail),
            data: None,
        }
    }

    /// 构造"会话未找到"错误
    pub fn session_not_found(session_id: &str) -> Self {
        JsonRpcError {
            code: Self::SESSION_NOT_FOUND,
            message: format!("Session not found: {}", session_id),
            data: None,
        }
    }

    /// 构造"设备离线"错误
    pub fn device_offline(device_id: &str) -> Self {
        JsonRpcError {
            code: Self::DEVICE_OFFLINE,
            message: format!("Device offline: {}", device_id),
            data: None,
        }
    }
}

// ==================== 便捷构造器 ====================

impl JsonRpcRequest {
    /// 创建新请求
    pub fn new(id: u64, method: &str, params: Option<serde_json::Value>) -> Self {
        JsonRpcRequest {
            id,
            method: method.to_string(),
            params,
        }
    }
}

impl JsonRpcResponse {
    /// 创建成功响应
    pub fn success(id: u64, result: serde_json::Value) -> Self {
        JsonRpcResponse {
            id,
            result: Some(result),
            error: None,
        }
    }

    /// 创建错误响应
    pub fn failure(id: u64, error: JsonRpcError) -> Self {
        JsonRpcResponse {
            id,
            result: None,
            error: Some(error),
        }
    }
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_request_serialization() {
        let req = JsonRpcRequest::new(
            1,
            "session/create",
            Some(serde_json::json!({"cli_type": "claude", "working_dir": "/project"})),
        );
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains(r#""id":1"#));
        assert!(json.contains(r#""method":"session/create""#));

        let restored: JsonRpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, req);
    }

    #[test]
    fn test_request_without_params() {
        let req = JsonRpcRequest::new(2, "session/list", None);
        let json = serde_json::to_string(&req).unwrap();
        // 无 params 时不应出现 params 字段
        assert!(!json.contains("params"));
        // 但依然可反序列化
        let restored: JsonRpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.method, "session/list");
        assert!(restored.params.is_none());
    }

    #[test]
    fn test_response_success() {
        let resp = JsonRpcResponse::success(1, serde_json::json!({"session_id": "sess-1"}));
        let json = serde_json::to_string(&resp).unwrap();
        assert!(json.contains(r#""result""#));
        assert!(!json.contains(r#""error""#));

        let restored: JsonRpcResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.result.unwrap()["session_id"], "sess-1");
        assert!(restored.error.is_none());
    }

    #[test]
    fn test_response_failure() {
        let err = JsonRpcError::method_not_found("session/delete");
        let resp = JsonRpcResponse::failure(1, err);
        let json = serde_json::to_string(&resp).unwrap();
        assert!(!json.contains(r#""result""#));
        assert!(json.contains(r#""error""#));
        assert!(json.contains("-32601"));
    }

    #[test]
    fn test_standard_error_codes() {
        assert_eq!(JsonRpcError::PARSE_ERROR, -32700);
        assert_eq!(JsonRpcError::METHOD_NOT_FOUND, -32601);
        assert_eq!(JsonRpcError::INVALID_PARAMS, -32602);
        assert_eq!(JsonRpcError::INTERNAL_ERROR, -32603);
        assert_eq!(JsonRpcError::SESSION_NOT_FOUND, -32001);
        assert_eq!(JsonRpcError::DEVICE_OFFLINE, -32003);
    }

    #[test]
    fn test_response_id_matching() {
        // 确保响应 id 与请求 id 一致（调用方负责匹配）
        let req = JsonRpcRequest::new(42, "test", None);
        let resp = JsonRpcResponse::success(req.id, serde_json::json!("ok"));
        assert_eq!(req.id, resp.id);
    }

    // ==================== 异常测试 ====================

    #[test]
    fn test_deserialize_request_missing_method() {
        let json = r#"{"id":1,"params":{}}"#;
        let result: Result<JsonRpcRequest, _> = serde_json::from_str(json);
        assert!(result.is_err(), "缺少 method 字段应该失败");
    }

    #[test]
    fn test_deserialize_request_missing_id() {
        let json = r#"{"method":"test"}"#;
        let result: Result<JsonRpcRequest, _> = serde_json::from_str(json);
        assert!(result.is_err(), "缺少 id 字段应该失败");
    }

    #[test]
    fn test_deserialize_response_both_result_and_error() {
        // 规范要求 result 和 error 互斥，但反序列化不会报错（需业务层检查）
        let json = r#"{"id":1,"result":"ok","error":{"code":-1,"message":"err"}}"#;
        let resp: JsonRpcResponse = serde_json::from_str(json).unwrap();
        assert!(resp.result.is_some());
        assert!(resp.error.is_some());
    }

    #[test]
    fn test_deserialize_response_empty() {
        let json = r#"{"id":1}"#;
        let resp: JsonRpcResponse = serde_json::from_str(json).unwrap();
        assert_eq!(resp.id, 1);
        assert!(resp.result.is_none());
        assert!(resp.error.is_none());
    }

    #[test]
    fn test_method_names_with_slash() {
        // 方法名应支持 / 分隔符（如 session/create）
        let req = JsonRpcRequest::new(1, "session/create", None);
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("session/create"));
    }

    #[test]
    fn test_large_params() {
        // 大参数测试
        let big_data = "x".repeat(10000);
        let req = JsonRpcRequest::new(
            1,
            "session/input",
            Some(serde_json::json!({"data": big_data})),
        );
        let json = serde_json::to_string(&req).unwrap();
        let restored: JsonRpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(
            restored.params.unwrap()["data"].as_str().unwrap().len(),
            10000
        );
    }
}
