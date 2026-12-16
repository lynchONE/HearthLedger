use crate::config::LlmConfig;
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

pub fn validate(cfg: &LlmConfig) -> Result<(), String> {
    if !cfg.enabled {
        return Err("请在「视觉识卡」启用视觉识卡。".into());
    }
    if cfg.provider != "ollama" && cfg.api_key.trim().is_empty() {
        return Err("请在「视觉识卡」填写 API Key 或选择本地 Ollama。".into());
    }
    if cfg.vision_model.trim().is_empty() {
        return Err("请先选择视觉模型，或关闭视觉识卡以使用 Windows 离线 OCR。".into());
    }
    Ok(())
}

/// 可选多模态视觉识卡：将合规截取的竞技场 3 张候选卡 PNG 交给视觉模型识别卡名
pub fn recognize_arena_with_vision(
    cfg: &LlmConfig,
    png_bytes: &[u8],
    hero_class_cn: &str,
) -> Result<(Vec<String>, String), String> {
    validate(cfg)?;
    let endpoint = resolve_chat_endpoint(cfg);
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    let data_url = format!("data:image/png;base64,{}", b64);

    let body = json!({
        "model": cfg.vision_model.trim(),
        "temperature": 0.1,
        "max_tokens": 300,
        "messages": [
            {
                "role": "user",
                "content": [
                    {
                        "type": "text",
                        "text": format!(
                            "这是炉石传说竞技场选牌（职业：{}）的 3 张候选卡截图。请从左到右仅回复以下三行：\n\
                            卡牌1：<中文卡名>\n卡牌2：<中文卡名>\n卡牌3：<中文卡名>",
                            hero_class_cn
                        )
                    },
                    {
                        "type": "image_url",
                        "image_url": { "url": data_url }
                    }
                ]
            }
        ]
    });

    let text = send_chat_request(cfg, &endpoint, body)?;
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        for prefix in [
            "卡牌1：",
            "卡牌2：",
            "卡牌3：",
            "卡牌1:",
            "卡牌2:",
            "卡牌3:",
        ] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let cleaned = rest
                    .trim()
                    .trim_matches(&['《', '》', '【', '】'][..])
                    .to_string();
                if !cleaned.is_empty() {
                    names.push(cleaned);
                }
            }
        }
    }
    Ok((names, text))
}

fn base_url(cfg: &LlmConfig) -> &str {
    let url = cfg.base_url.trim().trim_end_matches('/');
    if !url.is_empty() {
        return url
            .strip_suffix("/chat/completions")
            .or_else(|| url.strip_suffix("/responses"))
            .unwrap_or(url);
    }
    match cfg.provider.as_str() {
        "ollama" => "http://127.0.0.1:11434/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai",
        "openai" => "https://api.openai.com/v1",
        _ => "https://api.deepseek.com",
    }
}

fn resolve_chat_endpoint(cfg: &LlmConfig) -> String {
    let url = cfg.base_url.trim().trim_end_matches('/');
    let responses = url.ends_with("/responses")
        || (cfg.provider == "openai" && cfg.use_responses && !url.ends_with("/chat/completions"));
    let path = if responses {
        "responses"
    } else {
        "chat/completions"
    };
    format!("{}/{path}", base_url(cfg))
}

fn responses_body(mut body: Value) -> Value {
    let mut messages = body["messages"].take();
    if let Some(items) = messages.as_array_mut() {
        for message in items {
            if let Some(parts) = message["content"].as_array_mut() {
                for part in parts {
                    match part["type"].as_str() {
                        Some("image_url") => {
                            *part =
                                json!({"type":"input_image","image_url":part["image_url"]["url"]})
                        }
                        Some("text") => part["type"] = json!("input_text"),
                        _ => {}
                    }
                }
            }
        }
    }
    json!({"model":body["model"],"input":messages,"store":false,"stream":false,
        "max_output_tokens":body["max_tokens"].as_u64().unwrap_or(300).max(1024)})
}

// 只展示可识别的错误类别，避免网关在正文里回显请求内容、密钥或内部地址。
fn api_error(status: u16, description: &str, model: &str, listing: bool) -> String {
    let msg = description.to_lowercase();
    let detail = if status == 401 {
        "密钥无效或已过期，请核对 API Key。".into()
    } else if status == 403 {
        "当前密钥没有访问权限，请检查分组和客户端限制。".into()
    } else if status == 429 {
        "请求过多或额度不足，请检查限流和余额。".into()
    } else if listing && status == 404 {
        "没有找到模型列表接口，请检查 Base URL 是否包含 /v1，或手动填写分组支持的模型名。".into()
    } else if msg.contains("unsupported legacy protocol")
        || msg.contains("use /v1/responses")
        || msg.contains("only supports responses")
    {
        "网关要求 Responses 协议，请在视觉识卡切换接口。".into()
    } else if !listing
        && (msg.contains("model_not_found")
            || msg.contains("model_not_allowed")
            || msg.contains("invalid_model")
            || msg.contains("模型不存在")
            || msg.contains("不支持该模型")
            || (status == 404 && msg.contains("model") && !msg.contains("protocol")))
    {
        format!("当前分组找不到或不支持模型「{model}」。请在视觉识卡中读取可用模型并重新选择。")
    } else if status == 404 {
        format!("接口或模型「{model}」未找到。请先读取可用模型，核对分组、Base URL 和 Chat / Responses 协议。")
    } else if status == 400 || status == 422 {
        "请求格式不兼容，请检查接口协议和模型名。".into()
    } else if status == 402 {
        "账户余额不足，请检查服务商额度。".into()
    } else if status == 503 {
        "上游暂无可用账号，请核对模型分组或稍后重试。".into()
    } else {
        "网关请求失败，请检查服务状态。".into()
    };
    format!("HTTP {status} · {detail}")
}

fn request_json(cfg: &LlmConfig, endpoint: &str, body: Option<Value>) -> Result<Value, String> {
    use std::io::Read;
    let timeout = Duration::from_secs(cfg.timeout_seconds.clamp(5, 120));
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout(timeout)
        .build();
    let listing = body.is_none();
    let mut req = if listing {
        agent.get(endpoint)
    } else {
        agent.post(endpoint)
    };
    if !cfg.api_key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.api_key.trim()));
    }
    let model = body
        .as_ref()
        .and_then(|b| b["model"].as_str())
        .unwrap_or("")
        .to_owned();
    let res = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    let response = match res {
        Ok(r) if (200..300).contains(&r.status()) => r,
        Ok(_) => return Err("网关要求重定向，请直接填写最终 API 地址。".into()),
        Err(ureq::Error::Status(code, r)) => {
            let mut text = String::new();
            let _ = r.into_reader().take(8192).read_to_string(&mut text);
            return Err(api_error(code, &text, &model, listing));
        }
        Err(ureq::Error::Transport(e)) => {
            return Err(format!(
                "连接大模型服务失败（{:?}），请检查网络和地址。",
                e.kind()
            ))
        }
    };
    let data: Value = response
        .into_json()
        .map_err(|_| "接口未返回 JSON，请检查 Base URL 是否指向 API 而非管理页面。".to_string())?;
    if !data["error"].is_null() {
        return Err(api_error(200, &data["error"].to_string(), &model, listing));
    }
    Ok(data)
}

pub struct ModelCatalog {
    pub models: Vec<String>,
    /// 很多兼容网关只返回模型 ID。缺少声明时保留候选，不能按名称猜测能力。
    pub image_input: std::collections::BTreeMap<String, bool>,
}

fn supports_image_input(item: &Value) -> Option<bool> {
    for path in [
        "/input_modalities",
        "/architecture/input_modalities",
        "/modalities/input",
    ] {
        if let Some(modalities) = item.pointer(path).and_then(Value::as_array) {
            if !modalities.is_empty() && modalities.iter().all(Value::is_string) {
                return Some(
                    modalities
                        .iter()
                        .any(|v| matches!(v.as_str(), Some("image" | "input_image"))),
                );
            }
        }
    }
    item.pointer("/capabilities/vision")
        .and_then(Value::as_bool)
        .or_else(|| item["supports_vision"].as_bool())
}

pub fn list_models(cfg: &LlmConfig) -> Result<ModelCatalog, String> {
    if cfg.provider != "ollama" && cfg.api_key.trim().is_empty() {
        return Err("请先填写当前地址的 API Key。".into());
    }
    let data = request_json(cfg, &format!("{}/models", base_url(cfg)), None)?;
    let mut ids = std::collections::BTreeSet::new();
    let mut image_input = std::collections::BTreeMap::new();
    for item in data["data"].as_array().into_iter().flatten() {
        let Some(id) = item["id"].as_str().map(str::trim) else {
            continue;
        };
        if id.is_empty()
            || id.len() > 160
            || id.starts_with("sk-")
            || id.contains(char::is_control)
            || id == cfg.api_key
        {
            continue;
        }
        ids.insert(id.to_owned());
        if let Some(supported) = supports_image_input(item) {
            image_input.insert(id.to_owned(), supported);
        }
    }
    let models: Vec<_> = ids.into_iter().collect();
    if models.is_empty() {
        return Err("未读取到模型列表，请向网关管理员确认分组支持的模型。".into());
    }
    Ok(ModelCatalog {
        models,
        image_input,
    })
}

fn extract_answer(data: &Value) -> Result<String, String> {
    let mut text = data["choices"][0]["message"]["content"]
        .as_str()
        .or_else(|| data["output_text"].as_str())
        .unwrap_or_default()
        .trim()
        .to_owned();
    if text.is_empty() {
        text = data["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["type"] == "message")
            .flat_map(|item| item["content"].as_array().into_iter().flatten())
            .filter(|part| part["type"] == "output_text")
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
    }
    if text.trim().is_empty() {
        return Err("模型未返回正文，请检查接口协议和模型的推理配置。".into());
    }
    Ok(text.trim().chars().take(2400).collect())
}

fn send_chat_request(cfg: &LlmConfig, endpoint: &str, mut body: Value) -> Result<String, String> {
    if endpoint.ends_with("/responses") {
        body = responses_body(body);
    } else if cfg.provider == "deepseek" && endpoint.starts_with("https://api.deepseek.com/") {
        body["thinking"] = json!({"type":"disabled"});
    }
    extract_answer(&request_json(cfg, endpoint, Some(body))?)
}

#[cfg(test)]
mod gateway_tests {
    use super::*;
    use crate::config::AppConfig;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn config() -> LlmConfig {
        let mut cfg = AppConfig::default_with_data_dir("").llm;
        cfg.enabled = true;
        cfg.provider = "openai".into();
        cfg.base_url = "http://127.0.0.1:1/v1/".into();
        cfg.vision_model = "example".into();
        cfg.api_key = "test-only".into();
        cfg
    }

    #[test]
    fn explicit_routes_and_bases_do_not_duplicate_suffixes() {
        let mut cfg = config();
        assert_eq!(
            resolve_chat_endpoint(&cfg),
            "http://127.0.0.1:1/v1/chat/completions"
        );
        cfg.use_responses = true;
        assert_eq!(
            resolve_chat_endpoint(&cfg),
            "http://127.0.0.1:1/v1/responses"
        );
        cfg.base_url.push_str("chat/completions/");
        assert_eq!(
            resolve_chat_endpoint(&cfg),
            "http://127.0.0.1:1/v1/chat/completions"
        );
        cfg.base_url = "https://example.invalid/sub/v1/responses/".into();
        cfg.use_responses = false;
        assert_eq!(
            resolve_chat_endpoint(&cfg),
            "https://example.invalid/sub/v1/responses"
        );
        assert_eq!(base_url(&cfg), "https://example.invalid/sub/v1");
    }

    #[test]
    fn vision_input_must_be_declared_and_cannot_be_inferred_from_output() {
        assert_eq!(supports_image_input(&json!({"id":"example"})), None);
        assert_eq!(
            supports_image_input(&json!({"input_modalities":["text","image"]})),
            Some(true)
        );
        assert_eq!(
            supports_image_input(
                &json!({"architecture":{"input_modalities":["text"],"output_modalities":["image"]}})
            ),
            Some(false)
        );
        assert_eq!(
            supports_image_input(&json!({"capabilities":{"vision":true}})),
            Some(true)
        );
        assert_eq!(supports_image_input(&json!({"input_modalities":[]})), None);
    }

    #[test]
    fn vision_uses_responses_parts() {
        let data = responses_body(
            json!({"model":"vision","messages":[{"role":"user","content":[
            {"type":"text","text":"识别"},{"type":"image_url","image_url":{"url":"data:image/png;base64,a"}}]}]}),
        );
        let parts = &data["input"][0]["content"];
        assert_eq!(parts[0]["type"], "input_text");
        assert_eq!(parts[1]["type"], "input_image");
        assert_eq!(parts[1]["image_url"], "data:image/png;base64,a");
    }

    #[test]
    fn errors_separate_model_protocol_and_auth_without_echoing_keys() {
        let err = api_error(404, "model_not_found sk-private", "example", false);
        assert!(err.contains("分组") && err.contains("example") && !err.contains("sk-private"));
        assert!(api_error(404, "Unsupported legacy protocol", "", false).contains("要求 Responses"));
        assert!(api_error(401, "", "", false).contains("密钥"));
        assert!(api_error(404, "404 page not found", "", true).contains("列表接口"));
        assert!(api_error(404, "404 page not found", "example", false).contains("Base URL"));
    }

    #[test]
    fn loopback_gateway_lists_models_and_handles_responses_and_404() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut cfg = config();
        cfg.base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let fake = std::thread::spawn(move || {
            for (path, status, response) in [
                (
                    "GET /v1/models ",
                    "200 OK",
                    json!({"data":[{"id":"example"},{"id":"example"},{"id":"other"}]}),
                ),
                (
                    "POST /v1/chat/completions ",
                    "404 Not Found",
                    json!({"error":{"message":"Unsupported legacy protocol: Please use /v1/responses."}}),
                ),
                (
                    "POST /v1/responses ",
                    "200 OK",
                    json!({"output":[{"type":"reasoning"},{"type":"message","content":[{"type":"output_text","text":"卡牌1：甲\n卡牌2：乙\n卡牌3：丙"}]}]}),
                ),
            ] {
                let (mut sock, _) = listener.accept().unwrap();
                sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&sock);
                let mut start = String::new();
                reader.read_line(&mut start).unwrap();
                assert!(start.starts_with(path));
                let mut authenticated = false;
                let mut n = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if line
                        .trim()
                        .eq_ignore_ascii_case("authorization: bearer test-only")
                    {
                        authenticated = true;
                    }
                    if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                        n = v.trim().parse().unwrap();
                    }
                }
                assert!(authenticated);
                let mut bytes = vec![0; n];
                reader.read_exact(&mut bytes).unwrap();
                if path.contains("/responses ") {
                    let data: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(data["input"].as_array().unwrap().len(), 1);
                    assert_eq!(data["input"][0]["content"][1]["type"], "input_image");
                    assert_eq!(data["model"], "example");
                    assert!(data.get("messages").is_none());
                    assert_eq!(data["store"], false);
                }
                let data = response.to_string();
                write!(sock,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
            }
        });
        let catalog = list_models(&cfg).unwrap();
        assert_eq!(catalog.models, vec!["example", "other"]);
        assert!(catalog.image_input.is_empty());
        assert!(recognize_arena_with_vision(&cfg, b"test", "法师")
            .unwrap_err()
            .contains("要求 Responses"));
        cfg.use_responses = true;
        let (names, _) = recognize_arena_with_vision(&cfg, b"test", "法师").unwrap();
        assert_eq!(names, ["甲", "乙", "丙"]);
        fake.join().unwrap();
    }
}
