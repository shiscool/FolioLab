use super::{AiConfig, Provider};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

/// Keep HTTP separate from batching and UI. A test client can exercise the
/// exact prompts, response parsing and job lifecycle without a running model.
pub(crate) type Request =
    Arc<dyn Fn(&str, &str, Option<Value>) -> Result<Value, String> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Client {
    pub config: AiConfig,
    pub request: Request,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            config: AiConfig::default(),
            request: Arc::new(http),
        }
    }
}

fn extract_http_error_detail(resp: ureq::Response) -> Option<String> {
    let body = resp.into_string().ok()?;
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        for ptr in ["/error/message", "/message", "/detail", "/error"] {
            if let Some(s) = val.pointer(ptr).and_then(Value::as_str) {
                let msg = s.trim();
                if !msg.is_empty() {
                    return Some(msg.chars().take(180).collect());
                }
            }
        }
    }
    Some(trimmed.chars().take(160).collect())
}

fn http(url: &str, key: &str, body: Option<Value>) -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(15))
        .timeout(Duration::from_secs(if body.is_some() { 150 } else { 15 }))
        .redirects(3)
        .build();
    let mut req = if body.is_some() {
        agent.post(url)
    } else {
        agent.get(url)
    };
    if !key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", key.trim()));
    }
    let response = match body {
        Some(body) => req.set("Content-Type", "application/json").send_json(body),
        None => req.call(),
    }
    .map_err(|e| match e {
        ureq::Error::Status(401 | 403, resp) => match extract_http_error_detail(resp) {
            Some(d) => format!("身份验证失败（{d}），请核对 API Key 与模型权限。"),
            None => "身份验证失败，请核对 API Key 与模型权限。".into(),
        },
        ureq::Error::Status(404, resp) => match extract_http_error_detail(resp) {
            Some(d) => format!("接口或模型不存在（{d}），请核对 Base URL 和模型名称。"),
            None => "接口或模型不存在，请核对 Base URL 和模型名称。".into(),
        },
        ureq::Error::Status(code, resp) => match extract_http_error_detail(resp) {
            Some(d) => format!("AI 服务返回 HTTP {code}：{d}"),
            None => format!("AI 服务返回 HTTP {code}，请检查模型和服务状态。"),
        },
        ureq::Error::Transport(t) => {
            format!("无法连接 AI 服务或响应超时（{t}），请在设置中核对 Base URL、网络与 API Key。")
        }
    })?;
    if !(200..300).contains(&response.status()) {
        return Err(format!("AI 服务返回异常状态码 HTTP {}。", response.status()));
    }
    response
        .into_json::<Value>()
        .map_err(|_| "服务返回的不是有效 JSON，请确认地址指向模型 API。".into())
}

impl AiConfig {
    pub fn endpoint(&self) -> Result<String, String> {
        let base = self
            .base_url
            .trim()
            .trim_end_matches('/')
            .trim_end_matches("/chat/completions");
        let url = url::Url::parse(base)
            .map_err(|_| "请填写完整 AI 地址，包括 http:// 或 https://。".to_owned())?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || url.password().is_some()
            || !url.username().is_empty()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Base URL 请使用不含凭据、查询参数或锚点的 HTTP(S) 地址。".into());
        }
        if self.api_key.chars().any(char::is_control) {
            return Err("API Key 含有非法换行或控制字符。".into());
        }
        if url.path() == "/" && self.provider != Provider::Custom {
            Ok(format!("{base}/v1"))
        } else {
            Ok(base.to_owned())
        }
    }
}

pub(crate) fn list_models(client: &Client) -> Result<Vec<String>, String> {
    let config = &client.config;
    let base = config.endpoint()?;
    let key = &config.api_key;
    let names = |value: &Value, field: &str, key: &str| -> Vec<String> {
        let mut list: Vec<_> = value
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.get(key)?.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        list.sort();
        list.dedup();
        list
    };
    if config.provider == Provider::Ollama {
        let root = base.strip_suffix("/v1").unwrap_or(&base);
        if let Ok(value) = (client.request)(&format!("{root}/api/tags"), key, None) {
            let models = names(&value, "models", "name");
            if !models.is_empty() {
                return Ok(models);
            }
        }
    }
    let value = (client.request)(&format!("{base}/models"), key, None)?;
    let models = names(&value, "data", "id");
    if models.is_empty() {
        Err("已连接，但未返回可用模型列表，请手动填写模型名称。".into())
    } else {
        Ok(models)
    }
}

pub(super) fn extract_chat_text(value: &Value) -> Result<String, String> {
    if let Some(msg) = value.pointer("/choices/0/message") {
        if let Some(content) = msg.get("content") {
            if let Some(s) = content.as_str() {
                if !s.trim().is_empty() {
                    return Ok(s.to_owned());
                }
            } else if let Some(arr) = content.as_array() {
                let mut combined = String::new();
                for part in arr {
                    let piece = part
                        .as_str()
                        .or_else(|| part.get("text").and_then(Value::as_str))
                        .or_else(|| part.get("content").and_then(Value::as_str));
                    if let Some(t) = piece {
                        combined.push_str(t);
                    }
                }
                if !combined.trim().is_empty() {
                    return Ok(combined);
                }
            }
        }
        // Fallback for reasoning-only responses (e.g. DeepSeek R1 / thinking models)
        for field in ["reasoning_content", "reasoning"] {
            if let Some(s) = msg.get(field).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return Ok(s.to_owned());
                }
            }
        }
    }
    for ptr in [
        "/choices/0/text",
        "/output_text",
        "/message/content",
        "/response",
    ] {
        if let Some(s) = value.pointer(ptr).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return Ok(s.to_owned());
            }
        }
    }
    if let Some(err_msg) = value
        .pointer("/error/message")
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)
    {
        if !err_msg.trim().is_empty() {
            return Err(format!("AI 接口返回错误：{}", err_msg.trim()));
        }
    }
    Err("AI 回复没有正文，请检查所选模型是否支持 Chat Completions。".into())
}

pub(super) fn chat_completion_messages(
    client: &Client,
    messages: &[super::AiChatMessage],
) -> Result<String, String> {
    let config = &client.config;
    if config.model.trim().is_empty() {
        return Err("请先在设置中填写 AI 模型名称。".into());
    }
    let base = config.endpoint()?;
    let url = format!("{base}/chat/completions");
    let mut body = json!({
        "model": config.model.trim(),
        "temperature": 0.3,
        "stream": false,
        "messages": messages,
    });
    let effort = config.reasoning_effort.trim();
    if matches!(effort, "low" | "medium" | "high") {
        body["reasoning_effort"] = json!(effort);
    }
    let value = (client.request)(&url, &config.api_key, Some(body))?;
    extract_chat_text(&value)
}

pub(super) fn chat_completion_with_temp(
    client: &Client,
    system_prompt: &str,
    user_prompt: &str,
    temperature: f32,
) -> Result<String, String> {
    let config = &client.config;
    if config.model.trim().is_empty() {
        return Err("请先在设置中选择或填写 AI 模型。".into());
    }
    let base = config.endpoint()?;
    let url = format!("{base}/chat/completions");
    let mut body = json!({
        "model": config.model.trim(),
        "temperature": temperature,
        "stream": false,
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt}
        ]
    });
    let effort = config.reasoning_effort.trim();
    if matches!(effort, "low" | "medium" | "high") {
        body["reasoning_effort"] = json!(effort);
    }
    let value = (client.request)(&url, &config.api_key, Some(body))?;
    extract_chat_text(&value)
}

pub(super) fn chat_completion(
    client: &Client,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    chat_completion_with_temp(client, system_prompt, user_prompt, 0.2)
}
