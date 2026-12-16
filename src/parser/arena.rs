use crate::carddb::{Card, CardDb};
use crate::gamestate::{GameMode, GameTracker};
use crate::parser::deckstring;
use regex::Regex;
use std::sync::OnceLock;

/// 解析真实炉石 Arena.log（全面兼容国服第 10 赛季与标准竞技场日志格式）
pub fn parse_arena_log_line(line: &str, tracker: &mut GameTracker, db: &CardDb) -> bool {
    // 1. 进入竞技场或刷新套牌时输出完整套牌头：
    //    DraftManager.OnChoicesAndContents - Draft Deck ID: 1287208338, Hero Card = HERO_05
    static DECK_HEADER_RE: OnceLock<Regex> = OnceLock::new();
    let header_re = DECK_HEADER_RE.get_or_init(|| {
        Regex::new(
            r"DraftManager\.OnChoicesAndContents - Draft Deck ID:\s*(\d+),\s*Hero Card\s*=\s*([A-Za-z0-9_]+)",
        )
        .unwrap()
    });
    if let Some(cap) = header_re.captures(line) {
        let deck_id = cap[1].trim();
        let hero_id = cap[2].trim();
        let hero_class = db
            .get_by_id(hero_id)
            .map(|c| c.card_class)
            .unwrap_or_else(|| hero_id_to_class(hero_id).to_string());
        tracker.begin_arena_deck_sync(deck_id, &hero_class);
        tracker.mode_detail = "竞技场大厅 · 实时套牌同步".to_string();
        return true;
    }

    // 2. 竞技场套牌包含的每一张卡：
    //    DraftManager.OnChoicesAndContents - Draft deck contains card WW_814
    static CONTAINS_RE: OnceLock<Regex> = OnceLock::new();
    let contains_re =
        CONTAINS_RE.get_or_init(|| Regex::new(r"Draft deck contains card\s+([A-Za-z0-9_]+)").unwrap());
    if let Some(cap) = contains_re.captures(line) {
        let cid = cap[1].trim();
        let card = db.get_by_id(cid).unwrap_or_else(|| Card {
            id: cid.to_string(),
            name: cid.to_string(),
            card_type: "MINION".to_string(),
            ..Default::default()
        });
        tracker.push_arena_deck_card(card);
        return true;
    }

    // 3. 竞技场状态切换：SetDraftMode - ACTIVE_DRAFT_DECK / DRAFTING / IN_REWARDS / NO_ACTIVE_DRAFT
    static DRAFT_MODE_RE: OnceLock<Regex> = OnceLock::new();
    let dm_re = DRAFT_MODE_RE.get_or_init(|| Regex::new(r"SetDraftMode\s*-\s*([A-Z_]+)").unwrap());
    if let Some(cap) = dm_re.captures(line) {
        let dm = cap[1].trim();
        tracker.arena_draft.draft_mode = dm.to_string();
        match dm {
            "ACTIVE_DRAFT_DECK" => {
                tracker.mode = GameMode::ArenaDraft;
                tracker.mode_detail = format!(
                    "竞技场大厅 · {}套牌 ({}张)",
                    tracker.arena_draft.hero_name,
                    tracker.arena_draft.picked_cards.len()
                );
                tracker.arena_draft.clear_offers();
                tracker.arena_draft.picked_frame = None;
            }
            "DRAFTING" => {
                tracker.mode = GameMode::ArenaDraft;
                tracker.mode_detail = "竞技场 3 选 1 选牌中（按 Ctrl+Shift+S 离线识卡）".to_string();
            }
            "IN_REWARDS" | "NO_ACTIVE_DRAFT" => {
                tracker.arena_draft = crate::gamestate::ArenaDraftState {
                    draft_mode: dm.into(),
                    ..Default::default()
                };
                tracker.mode = GameMode::Idle;
                tracker.mode_detail = "竞技场结算 / 待开始新轮次".to_string();
            }
            _ => {}
        }
        return true;
    }

    // 4. 新开一轮竞技场选牌：DraftManager.OnBegin - Got new draft deck with ID: 1287205077
    if line.contains("DraftManager.OnBegin") {
        tracker.reset_arena_draft("");
        tracker.arena_draft.deck_id = line
            .rsplit_once("ID:")
            .map(|(_, id)| id.trim().to_string())
            .unwrap_or_default();
        return true;
    }

    // 5. 选定英雄：DraftManager.OnChosen(): hero=HERO_02
    static HERO_CHOSEN_RE: OnceLock<Regex> = OnceLock::new();
    let hc_re = HERO_CHOSEN_RE
        .get_or_init(|| Regex::new(r"DraftManager\.OnChosen\(\):\s*hero=([A-Za-z0-9_]+)").unwrap());
    if let Some(cap) = hc_re.captures(line) {
        let hero_id = cap[1].trim();
        let cls = db
            .get_by_id(hero_id)
            .map(|c| c.card_class)
            .unwrap_or_else(|| hero_id_to_class(hero_id).to_string());
        set_draft_hero(tracker, &cls);
        return true;
    }

    // 6. 选定单卡：Client chooses: 雷电崩鸣 (TTN_831)
    static CHOSEN_RE: OnceLock<Regex> = OnceLock::new();
    let chosen_re =
        CHOSEN_RE.get_or_init(|| Regex::new(r"Client chooses:\s*(.+?)\s*\(([A-Za-z0-9_]+)\)").unwrap());
    if let Some(cap) = chosen_re.captures(line) {
        let card_name = cap[1].trim();
        let card_id = cap[2].trim();
        let card = db.get_by_id(card_id).unwrap_or_else(|| Card {
            id: card_id.to_string(),
            name: card_name.to_string(),
            card_type: if card_id.starts_with("HERO_") {
                "HERO".to_string()
            } else {
                "MINION".to_string()
            },
            card_class: hero_id_to_class(card_id).to_string(),
            ..Default::default()
        });
        if card_id.starts_with("HERO_") {
            set_draft_hero(tracker, &card.card_class);
        } else if card.rarity.eq_ignore_ascii_case("LEGENDARY") && tracker.arena_draft.picked_cards.is_empty()
        {
            // 开局每次点开团队都产生同一种日志。只在游戏套牌列实际出现后提交整组。
            tracker.arena_draft.team_clicks.push(card.id);
            tracker.arena_draft.clear_offers();
        } else {
            tracker.pick_arena_card(card);
        }
        return true;
    }

    false
}

fn set_draft_hero(tracker: &mut GameTracker, cls: &str) {
    let id = std::mem::take(&mut tracker.arena_draft.deck_id);
    tracker.reset_arena_draft(cls);
    tracker.arena_draft.deck_id = id;
}

/// 解析 LoadingScreen.log：精确感知客户端场景切换（主界面 / 竞技场 / 战棋 / 对战）
pub fn parse_loading_screen_line(line: &str, tracker: &mut GameTracker) -> bool {
    static MODE_RE: OnceLock<Regex> = OnceLock::new();
    let re = MODE_RE.get_or_init(|| Regex::new(r"currMode=([A-Z_]+)").unwrap());
    let Some(cap) = re.captures(line) else {
        return false;
    };
    match &cap[1] {
        "DRAFT" => {
            if matches!(
                tracker.arena_draft.draft_mode.as_str(),
                "IN_REWARDS" | "NO_ACTIVE_DRAFT"
            ) {
                tracker.mode = GameMode::Idle;
                return true;
            }
            tracker.mode = GameMode::ArenaDraft;
            if tracker.arena_draft.draft_mode.is_empty() {
                tracker.arena_draft.draft_mode = "ACTIVE_DRAFT_DECK".to_string();
            }
            tracker.mode_detail = if tracker.arena_draft.draft_mode == "DRAFTING" {
                "竞技场 3 选 1 选牌中".to_string()
            } else {
                format!(
                    "竞技场大厅 · {}套牌 ({}张)",
                    tracker.arena_draft.hero_name,
                    tracker.arena_draft.picked_cards.len()
                )
            };
            true
        }
        // 对局类型由 Power.log 决定。已结算的对局在启动时不会重放。
        "GAMEPLAY" if tracker.mode == GameMode::ArenaDraft => {
            tracker.mode = GameMode::Idle;
            tracker.mode_detail = "等待对局日志".into();
            true
        }
        "GAMEPLAY" => false,
        _ => {
            tracker.mode = GameMode::Idle;
            tracker.mode_detail = match &cap[1] {
                "COLLECTIONMANAGER" => "我的收藏（悬浮窗自动隐藏）",
                "TOURNAMENT" => "传统对战选卡界面（悬浮窗自动隐藏）",
                "TAVERN_BRAWL" => "乱斗大厅（悬浮窗自动隐藏）",
                _ => "炉石主菜单（悬浮窗自动隐藏）",
            }
            .to_string();
            true
        }
    }
}

/// 解析 Decks.log：收集玩家全部已保存卡组到目录（不覆盖正在进行的竞技场套牌）
pub fn parse_decks_log_line(line: &str, tracker: &mut GameTracker, db: &CardDb) -> bool {
    // 只有排队时的代码能作为本局基准，收藏列表里最后一套牌不一定是出战套牌。
    if line.contains("Finding Game With Deck:") || line.contains("Starting Arena Game With Deck:") {
        tracker.reading_match_deck = line.contains("Finding Game With Deck:");
        tracker.queued_deck = None;
        tracker.pending_deck_name.clear();
        return false;
    }
    if let Some(pos) = line.find("### ") {
        tracker.pending_deck_name = line[pos + 4..].trim().to_string();
        return false;
    }
    if line.contains("# Deck ID:") {
        return false;
    }
    let queued = std::mem::take(&mut tracker.reading_match_deck);
    if let Some(pos) = line.find("AAE") {
        let candidate = line[pos..].split_whitespace().next().unwrap_or("");
        if candidate.len() >= 18 {
            if let Ok(mut deck) = deckstring::decode_deckstring(candidate, db) {
                if !tracker.pending_deck_name.is_empty() {
                    deck.name = tracker.pending_deck_name.clone();
                }
                if deck.total_cards >= 10 {
                    if queued {
                        tracker.queued_deck = Some(deck.clone());
                    }
                    tracker.upsert_known_deck(deck);
                    return true;
                }
            }
        }
    }
    false
}

fn hero_id_to_class(hero_id: &str) -> &'static str {
    let up = hero_id.to_uppercase();
    if up.starts_with("HERO_01") {
        "WARRIOR"
    } else if up.starts_with("HERO_02") {
        "SHAMAN"
    } else if up.starts_with("HERO_03") {
        "ROGUE"
    } else if up.starts_with("HERO_04") {
        "PALADIN"
    } else if up.starts_with("HERO_05") {
        "HUNTER"
    } else if up.starts_with("HERO_06") {
        "DRUID"
    } else if up.starts_with("HERO_07") {
        "WARLOCK"
    } else if up.starts_with("HERO_08") {
        "MAGE"
    } else if up.starts_with("HERO_09") {
        "PRIEST"
    } else if up.starts_with("HERO_10") {
        "DEMONHUNTER"
    } else if up.starts_with("HERO_11") {
        "DEATHKNIGHT"
    } else {
        "NEUTRAL"
    }
}
