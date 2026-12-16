use crate::ai::AiAdvice;
use crate::config::LlmConfig;
use crate::gamestate::{GameMode, GameSnapshot};
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

/// 构造发送给大模型的精简中文局面 Prompt（低 Token、响应快、高可读性）
pub fn build_tactical_prompt(snap: &GameSnapshot, local_advice: &AiAdvice) -> String {
    match snap.mode {
        GameMode::ArenaDraft if snap.arena_draft.choosing_hero() => format!(
            "请简要解释竞技场英雄选择。{} {} {}。保留原推荐，未推荐时不要指定职业，禁止编造数据。",
            local_advice.headline, local_advice.summary, local_advice.steps.join("；")
        ),
        GameMode::ArenaDraft => {
            let picked: Vec<String> = snap
                .arena_draft
                .picked_cards
                .iter()
                .map(|c| format!("{}({}费)", c.name, c.cost))
                .collect();
            let choices: Vec<String> = snap
                .arena_draft
                .current_choices
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    format!(
                        "{}. 【{}】({}费 {}/{} {})：{}",
                        i + 1,
                        c.name,
                        c.cost,
                        c.attack,
                        c.health,
                        c.card_type,
                        c.clean_text()
                    )
                })
                .collect();
            format!(
                "请用简洁中文（150字内）解释选取率和卡牌效果，保持下方推荐结论。\n\
                职业：{}\n第 {}/30 抓\n已选套牌({}张)：{}\n法力曲线(0~7+)：{:?}\n\
                本轮 3 选 1 候选：\n{}\n\
                按全职业选取率推荐，并列时参考当前职业。结论和样本如下：{}\n\
                禁止自行打分、改变推荐或编造数据。暂无唯一推荐时不要指定选哪张。",
                snap.arena_draft.hero_name,
                snap.arena_draft.pick_number,
                snap.arena_draft.picked_cards.len(),
                picked.join("、"),
                snap.arena_draft.deck_curve,
                choices.join("\n"),
                format!("{}\n{}", local_advice.headline, local_advice.steps.join("\n"))
            )
        }
        GameMode::Battlegrounds => {
            let my_board: Vec<String> = snap
                .my_board
                .iter()
                .map(|m| format!("{}({}/{})", m.name, m.attack, m.remaining_health()))
                .collect();
            let shop: Vec<String> = snap
                .bg_shop
                .iter()
                .map(|m| format!("{}({}星)", m.name, m.tech_level))
                .collect();
            format!(
                "你是炉石传说酒馆战棋万分教练。请用简洁中文（150字内）给出本回合最优操作顺序与转型方向。\n\
                第 {} 回合 | 酒馆 {} 本 | 铸币 {} | 血甲 {}+{}\n\
                我方阵容：{}\n酒馆商店：{}\n下轮对手情报：{}\n本地参考：{}",
                snap.turn,
                snap.bg_tier,
                snap.bg_gold,
                snap.my_hero_hp,
                snap.my_hero_armor,
                my_board.join("、"),
                shop.join("、"),
                snap.bg_current_opponent,
                local_advice.headline
            )
        }
        _ => {
            let my_hand: Vec<String> = snap
                .my_hand
                .iter()
                .map(|c| format!("{}({}费)", c.name, c.cost))
                .collect();
            let my_board: Vec<String> = snap
                .my_board
                .iter()
                .map(|m| {
                    format!(
                        "{}({}/{}{})",
                        m.name,
                        m.attack,
                        m.remaining_health(),
                        if m.can_attack_hero_now() { "可攻" } else { "" }
                    )
                })
                .collect();
            let opp_board: Vec<String> = snap
                .opp_board
                .iter()
                .map(|m| {
                    format!(
                        "{}({}/{}{}{})",
                        m.name,
                        m.attack,
                        m.remaining_health(),
                        if m.taunt { "嘲讽" } else { "" },
                        if m.divine_shield { "圣盾" } else { "" }
                    )
                })
                .collect();
            format!(
                "你是炉石传说传说分段教练。请用简洁中文（160字内）给出本回合最优打法顺序与防牌提醒。\n\
                模式：{} | 第 {} 回合 | 我方({}) {}血{}甲 法力 {}/{}\n\
                对手({}) {}血{}甲 | 敌方奥秘数：{}\n\
                我方手牌：{}\n我方场面：{}\n敌方场面：{}\n\
                本地引擎判断：{}（{}）\n\
                请直接给出编号步骤（1. 2. 3.），不要废话。",
                snap.mode_detail,
                snap.turn,
                snap.my_class_cn,
                snap.my_hero_hp,
                snap.my_hero_armor,
                snap.my_mana,
                snap.my_max_mana,
                snap.opp_class_cn,
                snap.opp_hero_hp,
                snap.opp_hero_armor,
                snap.opp_secrets.len(),
                my_hand.join("、"),
                my_board.join("、"),
                opp_board.join("、"),
                local_advice.headline,
                local_advice.summary
            )
        }
    }
}

/// 调用 OpenAI 兼容接口（支持 DeepSeek / Gemini OpenAI 端点 / OpenAI / 本地 Ollama）
pub fn request_llm_advice(
    cfg: &LlmConfig,
    snap: &GameSnapshot,
    local_advice: &AiAdvice,
) -> Result<String, String> {
    if !cfg.enabled {
        return Err("大模型参谋尚未启用，请先在控制面板开启并填写模型配置".to_string());
    }
    if cfg.provider != "ollama" && cfg.api_key.trim().is_empty() {
        return Err("尚未填写大模型 API Key（若使用本地 Ollama 可将服务商选为 ollama）".to_string());
    }
    let endpoint = resolve_chat_endpoint(cfg);
    let prompt = build_tactical_prompt(snap, local_advice);

    let body = json!({
        "model": if cfg.model.trim().is_empty() { "deepseek-chat" } else { cfg.model.trim() },
        "temperature": 0.25,
        "max_tokens": 400,
        "messages": [
            {
                "role": "system",
                "content": "你是专业炉石传说战术参谋，只输出精炼中文建议，绝不编造不存在的手牌或费用。"
            },
            {
                "role": "user",
                "content": prompt
            }
        ]
    });

    send_chat_request(cfg, &endpoint, body)
}

/// 可选多模态视觉识卡：将合规截取的竞技场 3 张候选卡 PNG 交给视觉模型识别卡名
pub fn recognize_arena_with_vision(
    cfg: &LlmConfig,
    png_bytes: &[u8],
    hero_class_cn: &str,
) -> Result<(Vec<String>, String), String> {
    if !cfg.enabled || cfg.vision_model.trim().is_empty() {
        return Err("未配置多模态视觉模型（将自动使用 Windows 原生离线中文 OCR）".to_string());
    }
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
        for prefix in ["卡牌1：", "卡牌2：", "卡牌3：", "卡牌1:", "卡牌2:", "卡牌3:"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let cleaned = rest.trim().trim_matches(&['《', '》', '【', '】'][..]).to_string();
                if !cleaned.is_empty() {
                    names.push(cleaned);
                }
            }
        }
    }
    Ok((names, text))
}

fn resolve_chat_endpoint(cfg: &LlmConfig) -> String {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if !base.is_empty() {
        if base.ends_with("/chat/completions") {
            return base.to_string();
        }
        return format!("{}/chat/completions", base);
    }
    match cfg.provider.as_str() {
        "ollama" => "http://127.0.0.1:11434/v1/chat/completions".to_string(),
        "gemini" => {
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".to_string()
        }
        "openai" => "https://api.openai.com/v1/chat/completions".to_string(),
        _ => "https://api.deepseek.com/v1/chat/completions".to_string(),
    }
}

fn send_chat_request(cfg: &LlmConfig, endpoint: &str, body: Value) -> Result<String, String> {
    let timeout = Duration::from_secs(cfg.timeout_seconds.clamp(5, 120));
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(timeout)
        .build();

    let mut req = agent
        .post(endpoint)
        .set("Content-Type", "application/json");
    if !cfg.api_key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.api_key.trim()));
    }

    let resp = req
        .send_json(body)
        .map_err(|e| format!("请求大模型接口失败（请检查网络/地址/密钥）: {}", e))?;

    let json_val: Value = resp
        .into_json()
        .map_err(|e| format!("解析大模型返回 JSON 失败: {}", e))?;

    let content = json_val["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "大模型返回结果中缺少有效内容字段".to_string())?;

    Ok(content.trim().to_string())
}
