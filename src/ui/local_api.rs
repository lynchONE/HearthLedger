use crate::config::QuestItem;
use crate::logwatch;
use crate::parser::deckstring;
use crate::ui::tracker::{compute_adaptive_scale, primary_work_area, system_dpi};
use crate::ui::tray::{CMD_TOGGLE_CLICK_THROUGH, CMD_TOGGLE_OVERLAYS, WM_APP_LAYOUT};
use crate::ui::SharedRuntime;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_COMMAND};

const DASHBOARD_HTML: &str = include_str!("dashboard.html");

/// 启动零第三方依赖的极轻量本机回环 HTTP API 服务（仅供主控面板 WebView2 使用，绑定 127.0.0.1 随机端口）
pub fn start_local_api_server(rt: Arc<SharedRuntime>) -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("绑定本机控制面板服务端口失败: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取本机服务端口失败: {}", e))?
        .port();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if rt.stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let rt_clone = Arc::clone(&rt);
            thread::spawn(move || {
                let _ = handle_connection(stream, &rt_clone);
            });
        }
    });

    Ok(port)
}

fn handle_connection(mut stream: TcpStream, rt: &Arc<SharedRuntime>) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];

    let mut content_len = 0usize;
    let expected_host = stream.local_addr().map_err(|e| e.to_string())?.to_string();
    let mut local_host = false;
    let mut json_body = false;
    let mut local_origin = true;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("host") {
                local_host = v.trim() == expected_host;
            }
            if k.eq_ignore_ascii_case("origin") {
                local_origin = v.trim() == format!("http://{expected_host}");
            }
            if k.eq_ignore_ascii_case("content-type") {
                json_body = v
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("application/json");
            }
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    if !local_host || !local_origin || (method == "POST" && !json_body) {
        write_json(
            &mut stream,
            "403 Forbidden",
            &json!({"error":"仅允许本机面板请求"}),
        );
        return Ok(());
    }
    let mut body_bytes = vec![0u8; content_len.min(2 * 1024 * 1024)];
    if content_len > 0 && !body_bytes.is_empty() {
        let _ = reader.read_exact(&mut body_bytes);
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                DASHBOARD_HTML.as_bytes(),
            );
        }
        ("GET", "/hearthledger.svg") => {
            write_response(
                &mut stream,
                "200 OK",
                "image/svg+xml",
                include_bytes!("../../assets/hearthledger.svg"),
            );
        }
        ("GET", "/api/state") => {
            let data = build_state_json(rt);
            write_json(&mut stream, "200 OK", &data);
        }
        ("GET", "/api/cards/search") => {
            let params = parse_query(query);
            let q = params.get("q").map(|s| s.as_str()).unwrap_or("");
            let cls = params.get("class").map(|s| s.as_str()).unwrap_or("");
            let hits = rt.card_db.search(q, cls, 8);
            let items: Vec<Value> = hits
                .into_iter()
                .map(|h| {
                    json!({
                        "id": h.card.id,
                        "name": h.card.name,
                        "cost": h.card.cost,
                        "attack": h.card.attack,
                        "health": h.card.health,
                        "rarity": h.card.rarity,
                        "card_type": h.card.card_type,
                        "card_class": h.card.card_class,
                        "text": h.card.clean_text(),
                    })
                })
                .collect();
            write_json(&mut stream, "200 OK", &json!({ "ok": true, "items": items }));
        }
        ("POST", "/api/action") => {
            let payload: Value = serde_json::from_slice(&body_bytes).unwrap_or(Value::Null);
            let res = dispatch_action(rt, &payload);
            write_json(&mut stream, "200 OK", &res);
        }
        _ => {
            write_json(
                &mut stream,
                "404 Not Found",
                &json!({ "ok": false, "error": "未找到对应的本机接口路径" }),
            );
        }
    }

    Ok(())
}

fn build_state_json(rt: &Arc<SharedRuntime>) -> Value {
    let mut cfg = rt.config.read().unwrap().clone();
    let has_key = !cfg.llm.api_key.is_empty();
    cfg.llm.api_key.clear();
    let (snap, advice) = rt.snapshot_with_advice();
    let toast = rt.toast.read().unwrap().clone();
    let log = rt.dashboard_log.read().unwrap().clone();
    let hs = *rt.hs_window.read().unwrap();
    let db_status = rt.card_db.status();
    let hidden = rt.overlays_hidden_manual.load(Ordering::Relaxed);
    let panels = super::visible_panels(&cfg.overlay, hs, &snap, hidden);
    let work = primary_work_area();
    let dpi = system_dpi();
    let effective_scale = compute_adaptive_scale(work, cfg.overlay.ui_scale);

    json!({
        "config": cfg,
        "has_llm_key": has_key,
        "snapshot": snap,
        "display_turn": snap.display_turn(),
        "advice": advice,
        "toast": toast,
        "dashboard_log": log,
        "hs_found": hs.is_some(),
        "card_db": db_status,
        "pick_stats": rt.pick_stats.read().unwrap().summary(),
        "overlays_visible": panels.iter().any(|v| *v),
        "panels": [panels[0],panels[1],panels[2] && snap.mode == crate::gamestate::GameMode::ArenaDraft, panels[2] && snap.is_mulligan],
        "paused": hidden,
        "screen": {
            "width": work.width(),
            "height": work.height(),
            "dpi": dpi,
            "dpi_pct": (dpi * 100) / 96,
            "effective_scale": (effective_scale * 100.0).round() as i32
        }
    })
}

fn dispatch_action(rt: &Arc<SharedRuntime>, body: &Value) -> Value {
    let act = body["action"].as_str().unwrap_or("");
    match act {
        "sync_picks" => {
            if let Some(mode) = body["underground"].as_bool() {
                let mut cfg = rt.config.write().unwrap();
                cfg.overlay.underground_stats = mode;
                if let Err(e) = cfg.save() {
                    return json!({"error":e.to_string()});
                }
                drop(cfg);
                *rt.pick_stats.write().unwrap() = Default::default();
                rt.recompute_snapshot_and_advice();
            }
            rt.sync_picks.store(true, Ordering::Relaxed);
            rt.sync_heroes.store(true, Ordering::Relaxed);
            json!({"ok":true,"message":"正在更新本补丁的竞技场选取率"})
        }
        "setup_log" => {
            let custom = rt.config.read().unwrap().log_config_path.clone();
            match logwatch::ensure_log_config(&custom) {
                Ok(msg) => {
                    rt.push_feedback("炉石 log.config 配置成功", msg.clone());
                    json!({ "ok": true, "message": msg })
                }
                Err(e) => {
                    rt.push_feedback("炉石日志配置失败", e.clone());
                    json!({ "ok": false, "error": e })
                }
            }
        }
        "sync_cards" => {
            rt.trigger_sync_cards_async();
            json!({ "ok": true, "message": "已开始后台同步中文全量卡牌库，请稍候..." })
        }
        "toggle_overlays" => {
            post_host_command(rt, CMD_TOGGLE_OVERLAYS);
            json!({ "ok": true })
        }
        "toggle_click_through" => {
            post_host_command(rt, CMD_TOGGLE_CLICK_THROUGH);
            json!({ "ok": true })
        }
        "demo" => {
            let scenario = body["scenario"].as_str().unwrap_or("constructed");
            rt.set_preview(Some(scenario));
            json!({ "ok": true })
        }
        "exit_demo" => {
            rt.set_preview(None);
            json!({ "ok": true })
        }
        "arena_reset" => {
            let cls = body["hero_class"].as_str().unwrap_or("MAGE");
            {
                let mut tr = rt.tracker.lock().unwrap();
                rt.preview.lock().unwrap().take();
                tr.reset_arena_draft(cls);
            }
            rt.recompute_snapshot_and_advice();
            rt.push_feedback(
                "已开启新一轮竞技场选牌",
                "已清空当前竞技场已选套牌，可按 Ctrl+Shift+S 离线 OCR 识卡或直接搜索 3 张候选卡查看选取率。",
            );
            json!({ "ok": true, "message": "已开启新一轮竞技场选牌" })
        }
        "arena_ocr" => {
            rt.trigger_arena_ocr_async();
            json!({ "ok": true, "message": "请在 10 秒内切回炉石选牌画面" })
        }
        "hero_options" => {
            let Ok(options) = serde_json::from_value::<[String; 3]>(body["classes"].clone()) else {
                return json!({"error":"请选择三个职业"});
            };
            if options.iter().enumerate().any(|(i, c)| {
                !crate::ai::picks::heroes::CLASSES.contains(&c.as_str()) || options[..i].contains(c)
            }) {
                return json!({"error":"请选择三个不同的职业"});
            }
            {
                let mut tr = rt.tracker.lock().unwrap();
                if tr.mode != crate::gamestate::GameMode::ArenaDraft
                    || !tr.arena_draft.choosing_hero()
                    || body["deck_id"].as_str() != Some(&tr.arena_draft.deck_id)
                    || rt.preview.lock().unwrap().is_some()
                {
                    return json!({"error":"本轮英雄选择已结束"});
                }
                tr.arena_draft.hero_options = options;
                tr.arena_draft.ocr_note = "手动指定候选职业".into();
            }
            rt.recompute_snapshot_and_advice();
            json!({"ok":true,"message":"已更新候选职业，请回游戏选择英雄"})
        }
        "arena_eval" => {
            let cls = body["hero_class"].as_str().unwrap_or("MAGE");
            let queries = body["cards"].as_array().cloned().unwrap_or_default();
            let mut matched = Vec::new();
            for qv in queries.iter().take(3) {
                let q = qv.as_str().unwrap_or("").trim();
                if q.is_empty() {
                    continue;
                }
                if let Some(c) = rt.card_db.get_by_id(q) {
                    matched.push(c);
                    continue;
                }
                let hit = rt
                    .card_db
                    .search(q, cls, 1)
                    .into_iter()
                    .next()
                    .or_else(|| rt.card_db.search(q, "", 1).into_iter().next());
                if let Some(h) = hit {
                    matched.push(h.card);
                }
            }
            if matched.is_empty() {
                return json!({ "ok": false, "error": "未能匹配到有效卡牌，请输入正确的中文卡名关键词或先同步全量卡牌库" });
            }
            {
                let mut tr = rt.tracker.lock().unwrap();
                rt.preview.lock().unwrap().take();
                tr.set_arena_choices(cls, matched, "竞技场工作台选取率对比".to_string());
            }
            rt.recompute_snapshot_and_advice();
            let adv = rt.advice.read().unwrap().clone();
            rt.push_feedback(adv.headline.clone(), adv.steps.join("\n"));
            json!({ "ok": true, "message": adv.headline })
        }
        "arena_pick" => {
            if rt.preview.lock().unwrap().is_some() {
                return json!({ "ok": false, "error":"请先退出预览，再为真实套牌添加卡牌" });
            }
            let slot = body["slot"].as_u64().unwrap_or(0) as usize;
            let picked = {
                let mut tr = rt.tracker.lock().unwrap();
                if let Some(card) = tr
                    .arena_draft
                    .current_choices
                    .get(slot)
                    .or_else(|| tr.arena_draft.pending_slots.as_ref()?.get(slot)?.as_ref())
                    .cloned()
                {
                    let name = card.name.clone();
                    tr.pick_arena_card(card);
                    Some((name, tr.arena_draft.picked_cards.len()))
                } else {
                    None
                }
            };
            match picked {
                Some((name, total)) => {
                    rt.recompute_snapshot_and_advice();
                    let msg = format!("已选【{}】入竞技场套牌（{}/30），已同步至记牌器", name, total);
                    rt.push_feedback(msg.clone(), msg.clone());
                    json!({ "ok": true, "message": msg })
                }
                None => json!({ "ok": false, "error": "当前槽位没有候选卡，请先识卡或搜卡" }),
            }
        }
        "import_deck" => {
            let text = body["deck_text"].as_str().unwrap_or("");
            match deckstring::parse_deck_input(text, &rt.card_db) {
                Ok(deck) => {
                    {
                        let mut tr = rt.tracker.lock().unwrap();
                        rt.preview.lock().unwrap().take();
                        tr.apply_imported_deck(&deck);
                    }
                    rt.recompute_snapshot_and_advice();
                    let msg = format!(
                        "卡组【{}】导入成功（{} · {} · 共 {} 张），已同步至右侧记牌器",
                        deck.name, deck.format, deck.hero_name, deck.total_cards
                    );
                    rt.push_feedback(format!("已导入卡组【{}】", deck.name), msg.clone());
                    json!({ "ok": true, "message": msg, "deck": deck })
                }
                Err(e) => {
                    rt.push_feedback("卡组代码解析失败", e.clone());
                    json!({ "ok": false, "error": e })
                }
            }
        }
        "add_quest" => {
            let name = body["name"].as_str().unwrap_or("").trim();
            let qtype = body["quest_type"].as_str().unwrap_or("play_cards");
            let target = body["target"].as_u64().unwrap_or(10).max(1) as u32;
            if name.is_empty() {
                return json!({ "ok": false, "error": "任务名称不能为空" });
            }
            let q = QuestItem {
                id: format!("q_{}", chrono::Local::now().timestamp_millis()),
                name: name.to_string(),
                quest_type: qtype.to_string(),
                class_filter: String::new(),
                current: 0,
                target,
                reward_xp: 1000,
                completed: false,
            };
            {
                rt.tracker.lock().unwrap().quests.push(q.clone());
                let mut cfg = rt.config.write().unwrap();
                cfg.quests.push(q);
                let _ = cfg.save();
            }
            rt.recompute_snapshot_and_advice();
            json!({ "ok": true, "message": format!("已添加任务：{}", name) })
        }
        "delete_quest" => {
            let qid = body["id"].as_str().unwrap_or("");
            {
                rt.tracker.lock().unwrap().quests.retain(|q| q.id != qid);
                let mut cfg = rt.config.write().unwrap();
                cfg.quests.retain(|q| q.id != qid);
                let _ = cfg.save();
            }
            rt.recompute_snapshot_and_advice();
            json!({ "ok": true, "message": "已移除该任务" })
        }
        "reset_quests" => {
            {
                let mut tr = rt.tracker.lock().unwrap();
                for q in &mut tr.quests {
                    q.current = 0;
                    q.completed = false;
                }
                let mut cfg = rt.config.write().unwrap();
                for q in &mut cfg.quests {
                    q.current = 0;
                    q.completed = false;
                }
                let _ = cfg.save();
            }
            rt.recompute_snapshot_and_advice();
            json!({ "ok": true, "message": "全部任务进度已重置" })
        }
        "save_overlay" => {
            let res = {
                let mut cfg = rt.config.write().unwrap();
                if let Some(v) = body["enabled"].as_bool() {
                    cfg.overlay.enabled = v;
                }
                if let Some(v) = body["auto_dock"].as_bool() {
                    cfg.overlay.auto_dock = v;
                }
                if let Some(v) = body["hover_preview"].as_bool() {
                    cfg.overlay.hover_preview = v;
                }
                if let Some(v) = body["opponent_badges"].as_bool() {
                    cfg.overlay.opponent_badges = v;
                }
                if let Some(v) = body["opponent_forecast"].as_bool() {
                    cfg.overlay.opponent_forecast = v;
                }
                if let Some(v) = body["show_mulligan"].as_bool() {
                    cfg.overlay.show_mulligan = v;
                }
                if let Some(v) = body["auto_arena"].as_bool() {
                    cfg.overlay.auto_arena = v;
                }
                if let Some(v) = body["show_in_background"].as_bool() {
                    cfg.overlay.show_in_background = v;
                }
                if let Some(v) = body["click_through"].as_bool() {
                    cfg.overlay.click_through = v;
                }
                if let Some(v) = body["show_left"].as_bool() {
                    cfg.overlay.show_left = v;
                }
                if let Some(v) = body["show_right"].as_bool() {
                    cfg.overlay.show_right = v;
                }
                if let Some(v) = body["show_draft_scores"].as_bool() {
                    cfg.overlay.show_draft_scores = v;
                }
                if let Some(v) = body["opacity"].as_f64() {
                    cfg.overlay.opacity = (v as f32).clamp(0.45, 1.0);
                }
                if let Some(v) = body["ui_scale"].as_f64() {
                    cfg.overlay.ui_scale = (v as f32).clamp(0.8, 1.6);
                }
                if let Some(v) = body["side_width"].as_i64() {
                    let w = (v as i32).clamp(250, 460);
                    cfg.overlay.left_width = w;
                    cfg.overlay.right_width = w;
                }
                cfg.save()
            };
            rt.notify_ui(WM_APP_LAYOUT);
            rt.recompute_snapshot_and_advice();
            match res {
                Ok(()) => json!({ "ok": true, "message": "悬浮窗设置已保存" }),
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "llm_models" => {
            let mut cfg = rt.config.read().unwrap().llm.clone();
            // URL 或服务商变更时，绝不向新地址发送原密钥。
            update_llm_connection(&mut cfg, body);
            match crate::ai::llm::list_models(&cfg) {
                Ok(catalog) => json!({"ok":true, "models":catalog.models, "image_input":catalog.image_input}),
                Err(error) => json!({"ok":false,"error":error}),
            }
        }
        "save_llm" => {
            let res = {
                let mut saved = rt.config.write().unwrap();
                let mut cfg = saved.clone();
                if let Some(v) = body["enabled"].as_bool() {
                    cfg.llm.enabled = v;
                }
                update_llm_connection(&mut cfg.llm, body);
                if let Some(v) = body["use_responses"].as_bool() {
                    cfg.llm.use_responses = v;
                }
                if let Some(v) = body["vision_model"].as_str() {
                    cfg.llm.vision_model = v.trim().to_string();
                }
                if cfg.llm.enabled {
                    if let Err(e) = crate::ai::llm::validate(&cfg.llm) {
                        return json!({"ok":false,"error":e});
                    }
                }
                cfg.save().map(|_| *saved = cfg)
            };
            match res {
                Ok(()) => {
                    json!({ "ok": true, "message": "识卡设置已保存" })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        _ => json!({ "ok": false, "error": "不支持的操作指令" }),
    }
}

fn update_llm_connection(cfg: &mut crate::config::LlmConfig, body: &Value) {
    if let Some(provider) = body["provider"].as_str() {
        if cfg.provider != provider {
            cfg.api_key.clear();
            cfg.provider = provider.to_string();
        }
    }
    if let Some(base) = body["base_url"].as_str().map(str::trim) {
        if cfg.base_url.trim_end_matches('/') != base.trim_end_matches('/') {
            cfg.api_key.clear();
        }
        cfg.base_url = base.to_string();
    }
    if let Some(key) = body["api_key"].as_str() {
        cfg.api_key = key.trim().to_string();
    }
}

fn post_host_command(rt: &Arc<SharedRuntime>, cmd: u32) {
    let raw = rt.host_hwnd_raw.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_COMMAND, WPARAM(cmd as usize), LPARAM(0));
        }
    }
}

fn write_json(stream: &mut TcpStream, status: &str, val: &Value) {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    write_response(stream, status, "application/json; charset=utf-8", &bytes);
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn parse_query(q: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k), percent_decode(v));
        }
    }
    map
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod llm_connection_tests {
    use super::*;
    #[test]
    fn match_tracking_does_not_offer_turn_advice() {
        let rt = SharedRuntime::new(
            crate::config::AppConfig::default_with_data_dir("target/test-fixtures"),
            crate::carddb::CardDb::new(std::path::Path::new("target/test-fixtures")),
        );
        rt.set_preview(Some("constructed"));
        let (snap, hints) = rt.snapshot_with_advice();
        assert!(snap.is_demo);
        assert!(hints.headline.is_empty() && hints.steps.is_empty() && hints.summary.is_empty());
        for action in ["run_llm", "open_coach", "coach_settings", "clear_coach"] {
            let reply = dispatch_action(&rt, &json!({"action":action}));
            assert_eq!(reply["error"], "不支持的操作指令");
        }
    }

    #[test]
    fn same_base_reuses_key_but_a_different_gateway_never_gets_it() {
        let mut cfg = crate::config::AppConfig::default_with_data_dir("").llm;
        cfg.api_key = "test-only".into();
        let base = cfg.base_url.clone();
        update_llm_connection(&mut cfg, &json!({"base_url": format!("{base}/"),"use_responses":true}));
        assert_eq!(cfg.api_key, "test-only");
        update_llm_connection(&mut cfg, &json!({"base_url":"https://example.invalid/v1"}));
        assert!(cfg.api_key.is_empty());
        update_llm_connection(&mut cfg, &json!({"api_key":"replacement"}));
        assert_eq!(cfg.api_key, "replacement");
        update_llm_connection(&mut cfg, &json!({"provider":"openai"}));
        assert!(cfg.api_key.is_empty());
    }
}
