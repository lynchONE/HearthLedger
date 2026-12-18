use crate::carddb::{class_cn, race_cn, Card, CardDb};
use crate::config::QuestItem;
use crate::counters::Counters;
use crate::parser::deckstring::DecodedDeck;
use chrono::Local;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// 当前检测到的炉石游戏模式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GameMode {
    Idle,
    Constructed,
    ArenaDraft,
    ArenaMatch,
    Battlegrounds,
}

impl GameMode {
    pub fn label_cn(&self) -> &'static str {
        match self {
            GameMode::Idle => "待机 / 主菜单",
            GameMode::Constructed => "传统对战",
            GameMode::ArenaDraft => "竞技场选牌 (3选1)",
            GameMode::ArenaMatch => "竞技场实战",
            GameMode::Battlegrounds => "酒馆战棋",
        }
    }
}

/// 单个对局实体的完整状态
#[derive(Debug, Clone, Default, Serialize)]
pub struct Entity {
    #[serde(skip)]
    pub entry: crate::match_info::Entry,
    pub id: i32,
    pub card_id: String,
    pub name: String,
    pub controller: i32,
    pub zone: String, // DECK / HAND / PLAY / GRAVEYARD / SECRET / SETASIDE / REMOVEDFROMGAME
    pub zone_pos: i32,
    pub card_type: String, // MINION / SPELL / WEAPON / HERO / HERO_POWER / LOCATION
    pub card_class: String,
    pub rarity: String,
    pub cost: i32,
    pub attack: i32,
    pub health: i32,
    pub damage: i32,
    pub armor: i32,
    pub durability: i32,
    pub taunt: bool,
    pub divine_shield: bool,
    pub windfury: bool,
    pub charge: bool,
    pub rush: bool,
    pub lifesteal: bool,
    pub poisonous: bool,
    pub reborn: bool,
    pub stealth: bool,
    pub immune: bool,
    pub elusive: bool,
    pub untargetable: bool,
    pub frozen: bool,
    pub dormant: bool,
    pub exhausted: bool,
    pub cant_attack: bool,
    pub num_attacks_this_turn: i32,
    pub spell_power: i32,
    pub tech_level: i32,
    pub race: String,
    pub battlecry: bool,
    pub deathrattle: bool,
    #[serde(skip)]
    pub dredge: bool,
    pub secret: bool,
    pub created_by: i32,
    #[serde(skip)]
    pub trace: crate::opponent::Trace,
    #[serde(skip)]
    pub deck: crate::deck_events::Trace,
    pub drawn_turn: i32,
    pub text: String,
    #[serde(skip)]
    pub has_base_stats: bool,
    #[serde(skip)]
    pub base_cost: i32,
    #[serde(skip)]
    pub base_attack: i32,
    #[serde(skip)]
    pub base_health: i32,
    #[serde(skip)]
    pub countered: bool,
    #[serde(skip)]
    pub stolen: bool,
}

impl Entity {
    pub fn is_coin(&self) -> bool {
        self.card_id == "GAME_005" || self.card_id.starts_with("GAME_005_") || self.name == "幸运币"
    }

    pub fn is_stolen(&self) -> bool {
        self.stolen
            || (self.trace.original_owner > 0
                && self.controller > 0
                && self.trace.original_owner != self.controller)
    }

    pub fn remaining_health(&self) -> i32 {
        (self.health - self.damage).max(0)
    }

    /// 从卡牌库补充缺失的中文名称、默认身材、描述与机制
    pub fn enrich_from_db(&mut self, db: &CardDb) {
        if self.card_id.is_empty() {
            return;
        }
        if let Some(c) = db.get_by_id(&self.card_id) {
            self.name = c.name.clone();
            self.has_base_stats = true;
            self.base_cost = c.cost;
            self.base_attack = c.attack;
            self.base_health = if c.card_type == "WEAPON" && c.health == 0 {
                c.durability
            } else {
                c.health
            };
            if self.card_type.is_empty() {
                self.card_type = c.card_type.clone();
            }
            if self.card_class.is_empty() {
                self.card_class = c.card_class.clone();
            }
            if self.rarity.is_empty() {
                self.rarity = c.rarity.clone();
            }
            if self.cost == 0 && c.cost > 0 {
                self.cost = c.cost;
            }
            if self.attack == 0 && c.attack > 0 {
                self.attack = c.attack;
            }
            if self.health == 0 && c.health > 0 {
                self.health = c.health;
            }
            if self.durability == 0 && c.durability > 0 {
                self.durability = c.durability;
            }
            if self.tech_level == 0 && c.tech_level > 0 {
                self.tech_level = c.tech_level;
            }
            if self.race.is_empty() {
                self.race = c.primary_race().to_string();
            }
            if c.has_mechanic("BATTLECRY") {
                self.battlecry = true;
            }
            if c.has_mechanic("DEATHRATTLE") {
                self.deathrattle = true;
            }
            if c.has_mechanic("SECRET") {
                self.secret = true;
            }
            if c.has_mechanic("TAUNT") {
                self.taunt = true;
            }
            if c.has_mechanic("DIVINE_SHIELD") {
                self.divine_shield = true;
            }
            if c.has_mechanic("CHARGE") {
                self.charge = true;
            }
            if c.has_mechanic("RUSH") {
                self.rush = true;
            }
            if c.has_mechanic("SPELLPOWER") && self.spell_power == 0 {
                self.spell_power = 1;
            }
            self.text = c.clean_text();
        }
    }
}

/// 记牌条展示视图（聚合同名卡并附带实时抽牌概率）
#[derive(Debug, Clone, Serialize)]
pub struct DeckCardView {
    pub card_id: String,
    pub name: String,
    pub cost: i32,
    pub rarity: String,
    pub card_type: String,
    pub remaining: i32,
    pub total: i32,
    pub draw_prob_pct: f32,
    pub created: bool,
    #[serde(default)]
    pub base_cost: i32,
    #[serde(default)]
    pub stat_delta: String,
    #[serde(default)]
    pub stolen: bool,
    #[serde(default)]
    pub countered: bool,
    #[serde(default)]
    pub art_override: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default)]
    pub discover_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_card: Option<Box<DeckCardView>>,
}

impl Default for DeckCardView {
    fn default() -> Self {
        Self {
            card_id: String::new(),
            name: String::new(),
            cost: 0,
            rarity: String::new(),
            card_type: String::new(),
            remaining: 0,
            total: 0,
            draw_prob_pct: 0.0,
            created: false,
            base_cost: -1,
            stat_delta: String::new(),
            stolen: false,
            countered: false,
            art_override: String::new(),
            source_name: String::new(),
            discover_note: String::new(),
            sub_card: None,
        }
    }
}

impl From<&Entity> for DeckCardView {
    fn from(e: &Entity) -> Self {
        let stat_delta = if e.has_base_stats
            && matches!(e.card_type.as_str(), "MINION" | "WEAPON")
            && e.zone == "HAND"
        {
            let cur_h = if e.card_type == "WEAPON" && e.health == 0 {
                e.durability
            } else {
                e.health
            };
            let da = e.attack - e.base_attack;
            let dh = cur_h - e.base_health;
            if da != 0 || dh != 0 {
                format!("({:+}/{:+})", da, dh)
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        Self {
            card_id: e.card_id.clone(),
            name: if !e.name.is_empty() {
                e.name.clone()
            } else if !e.card_id.is_empty() {
                e.card_id.clone()
            } else {
                "未识别卡牌".into()
            },
            cost: e.cost,
            rarity: e.rarity.clone(),
            card_type: e.card_type.clone(),
            remaining: 1,
            total: 1,
            draw_prob_pct: 0.,
            created: e.created_by > 0,
            base_cost: if e.has_base_stats { e.base_cost } else { -1 },
            stat_delta,
            stolen: e.is_stolen(),
            countered: e.countered,
            art_override: String::new(),
            source_name: String::new(),
            discover_note: String::new(),
            sub_card: None,
        }
    }
}

/// 线索跟随实体移动，统计预测不写回卡牌身份。
#[derive(Debug, Clone, Default, Serialize)]
pub struct OpponentHandCard {
    pub entity_id: i32,
    pub zone_pos: i32,
    pub drawn_turn: i32,
    pub is_coin: bool,
    pub is_created: bool,
    pub known_name: String,
    pub known_id: String,
    pub clue: crate::opponent::Clue,
    pub cost: i32,
    #[serde(default)]
    pub drawn_by_effect: bool,
    #[serde(default)]
    pub seq_index: u8,
}

/// 敌方活跃奥秘及排除后剩余候选名单
#[derive(Debug, Clone, Serialize)]
pub struct ActiveSecret {
    pub entity_id: i32,
    pub class_id: String,
    pub played_turn: i32,
    pub possible_names: Vec<String>,
}

/// 酒馆战棋对手随从快照
#[derive(Debug, Clone, Serialize)]
pub struct BgMinionSnap {
    pub card_id: String,
    pub name: String,
    pub attack: i32,
    pub health: i32,
    pub tech_level: i32,
    pub race: String,
    pub keywords: Vec<String>,
}

/// 酒馆战棋对手上次碰面信息快照
#[derive(Debug, Clone, Serialize)]
pub struct BgOpponentSnapshot {
    pub hero_card_id: String,
    pub hero_name: String,
    pub health: i32,
    pub armor: i32,
    pub tech_level: i32,
    pub triples: i32,
    pub last_seen_turn: i32,
    pub dominant_tribe: String,
    pub estimated_power: i32,
    pub last_board: Vec<BgMinionSnap>,
}

/// 竞技场 3 选 1 与当前竞技场套牌实时状态
#[derive(Debug, Clone, Default, Serialize)]
pub struct ArenaDraftState {
    pub deck_id: String,
    /// DRAFTING（正在3选1选牌） / ACTIVE_DRAFT_DECK（套牌已就绪在竞技场大厅） / IN_REWARDS / NO_ACTIVE_DRAFT
    pub draft_mode: String,
    pub hero_class: String,
    pub hero_name: String,
    // 选英雄和选卡分开保存，英雄不会进入牌库或占用选牌次数。
    pub hero_options: [String; 3],
    pub hero_rows: Vec<crate::ai::picks::heroes::HeroRow>,
    pub picked_cards: Vec<Card>,
    pub current_choices: Vec<Card>,
    pub pending_slots: Option<[Option<Card>; 3]>,
    // 识别结果只对当时的三张牌有效。日志可能比换牌动画先到。
    #[serde(skip)]
    pub choice_frame: Option<crate::ocr::DraftFrame>,
    #[serde(skip)]
    pub picked_frame: Option<crate::ocr::DraftFrame>,
    pub team_preview: bool,
    /// 开局传说团队的展开动作只用于核对，不能作为已选卡计数。
    #[serde(skip)]
    pub team_clicks: Vec<String>,
    pub pick_number: usize,
    pub deck_curve: [u32; 8], // 0, 1, 2, 3, 4, 5, 6, 7+
    pub ocr_note: String,
}

impl ArenaDraftState {
    pub fn choosing_hero(&self) -> bool {
        self.draft_mode == "DRAFTING"
            && self.hero_class.is_empty()
            && self.picked_cards.is_empty()
            && self.team_clicks.is_empty()
            && self.current_choices.is_empty()
            && self.pending_slots.is_none()
    }

    pub fn clear_offers(&mut self) {
        self.hero_options = Default::default();
        self.hero_rows.clear();
        self.current_choices.clear();
        self.pending_slots = None;
        self.choice_frame = None;
        self.ocr_note.clear();
    }

    pub fn logged_ids(&self) -> Vec<String> {
        self.team_clicks
            .iter()
            .cloned()
            .chain(self.picked_cards.iter().map(|c| c.id.clone()))
            .collect()
    }

    pub fn counts_pending(&self) -> bool {
        self.draft_mode == "ACTIVE_DRAFT_DECK" && self.picked_cards.len() < 30
    }

    pub fn recompute_curve(&mut self) {
        self.deck_curve = [0; 8];
        for c in &self.picked_cards {
            let idx = (c.cost.clamp(0, 7)) as usize;
            self.deck_curve[idx] += 1;
        }
        self.pick_number = (self.picked_cards.len() + 1).min(30);
    }
}

/// 渲染层使用的不可变实时局面快照
#[derive(Debug, Clone, Serialize)]
pub struct GameSnapshot {
    pub table: crate::match_info::Table,
    pub mode: GameMode,
    pub mode_detail: String,
    pub turn: i32,
    pub is_my_turn: bool,
    pub step: String,
    pub is_mulligan: bool,
    pub my_stats: Counters,
    pub opp_stats: Counters,
    pub is_demo: bool,

    pub my_name: String,
    pub my_class: String,
    pub my_class_cn: String,
    pub my_hero_hp: i32,
    pub my_hero_max_hp: i32,
    pub my_hero_armor: i32,
    pub my_hero_atk: i32,
    pub my_weapon: Option<Entity>,
    pub my_mana: i32,
    pub my_max_mana: i32,
    pub my_max_mana_cap: i32,
    pub my_hero_power_name: String,
    pub my_hero_power_cost: i32,
    pub my_hero_power_used: bool,

    pub opp_name: String,
    pub opp_class: String,
    pub opp_class_cn: String,
    pub opp_hero_hp: i32,
    pub opp_hero_max_hp: i32,
    pub opp_hero_armor: i32,
    pub opp_hero_atk: i32,
    pub opp_mana: i32,
    pub opp_max_mana: i32,
    pub opp_max_mana_cap: i32,

    pub my_hand: Vec<Entity>,
    pub my_board: Vec<Entity>,
    pub opp_board: Vec<Entity>,
    pub opp_hand: Vec<OpponentHandCard>,

    pub my_deck_name: String,
    pub my_deck_code: String,
    pub my_deck_remaining: Vec<DeckCardView>,
    pub deck_order: Vec<crate::deck_order::Positioned>,
    #[serde(default)]
    pub current_choices: Vec<DeckCardView>,
    #[serde(default)]
    pub deck_wr: (u32, u32),
    #[serde(default)]
    pub matchup_wr: (u32, u32),
    pub my_inserts: crate::deck_events::Report,
    pub opp_inserts: crate::deck_events::Report,
    pub my_deck_count: i32,
    pub my_deck_curve: [u32; 8],
    pub my_graveyard: Vec<DeckCardView>,
    pub opp_graveyard: Vec<DeckCardView>,
    pub my_played_cards: Vec<DeckCardView>,

    pub opp_played_cards: Vec<DeckCardView>,
    pub opponent: crate::opponent::Report,
    pub opp_deck_count: i32,
    pub opp_secrets: Vec<ActiveSecret>,

    pub arena_draft: ArenaDraftState,

    pub bg_tier: i32,
    pub bg_gold: i32,
    pub bg_triples: i32,
    pub bg_shop: Vec<Entity>,
    pub bg_opponents: Vec<BgOpponentSnapshot>,
    pub bg_current_opponent: String,

    pub known_decks: Vec<DecodedDeck>,
    pub quests: Vec<QuestItem>,
    pub log_status: String,
    pub updated_at: String,
}

impl GameSnapshot {
    /// 传统和竞技场日志中双方每人行动一次各增加一个 TURN。
    pub fn display_turn(&self) -> i32 {
        match self.mode {
            GameMode::Constructed | GameMode::ArenaMatch => (self.turn + 1) / 2,
            _ => self.turn,
        }
    }

    pub fn opening_cards(&self) -> impl Iterator<Item = &Entity> {
        self.my_hand.iter().filter(|c| !c.is_coin())
    }

    pub fn opponent_slots(&self) -> usize {
        if self.turn > 0
            && self.step.starts_with("MAIN_")
            && matches!(self.mode, GameMode::ArenaMatch | GameMode::Constructed)
            && self
                .opp_hand
                .iter()
                .enumerate()
                .all(|(i, c)| c.zone_pos == i as i32 + 1)
        {
            self.opp_hand.len()
        } else {
            0
        }
    }
    // 等待三/四张卡及位置全部到齐，防止半帧或未知牌导致其余提示错位。
    pub fn opening_count(&self) -> usize {
        if !self.is_mulligan || !matches!(self.mode, GameMode::Constructed | GameMode::ArenaMatch) {
            return 0;
        }
        let n = self.opening_cards().count();
        if !matches!(n, 3 | 4)
            || self
                .opening_cards()
                .enumerate()
                .any(|(i, c)| c.card_id.is_empty() || c.zone_pos != (i + 1) as i32)
        {
            return 0;
        }
        n
    }

    pub fn unidentified_deck_count(&self) -> i32 {
        (self.my_deck_count - self.my_deck_remaining.iter().map(|c| c.remaining).sum::<i32>()).max(0)
    }

    pub fn discover_count(&self) -> usize {
        if self.in_match()
            && !self.is_mulligan
            && (2..=4).contains(&self.current_choices.len())
            && self.table.options.show_discover_overlay
        {
            self.current_choices.len()
        } else {
            0
        }
    }
}

impl Default for GameSnapshot {
    fn default() -> Self {
        Self {
            table: Default::default(),
            mode: GameMode::Idle,
            mode_detail: "等待炉石对局或演示启动".to_string(),
            turn: 0,
            is_my_turn: false,
            step: String::new(),
            is_mulligan: false,
            my_stats: Default::default(),
            opp_stats: Default::default(),
            is_demo: false,
            my_name: "我方".to_string(),
            my_class: String::new(),
            my_class_cn: "未知职业".to_string(),
            my_hero_hp: 30,
            my_hero_max_hp: 30,
            my_hero_armor: 0,
            my_hero_atk: 0,
            my_weapon: None,
            my_mana: 0,
            my_max_mana: 0,
            my_max_mana_cap: 10,
            my_hero_power_name: String::new(),
            my_hero_power_cost: 2,
            my_hero_power_used: false,
            opp_name: "对手".to_string(),
            opp_class: String::new(),
            opp_class_cn: "未知职业".to_string(),
            opp_hero_hp: 30,
            opp_hero_max_hp: 30,
            opp_hero_armor: 0,
            opp_hero_atk: 0,
            opp_mana: 0,
            opp_max_mana: 0,
            opp_max_mana_cap: 10,
            my_hand: Vec::new(),
            my_board: Vec::new(),
            opp_board: Vec::new(),
            opp_hand: Vec::new(),
            my_deck_name: String::new(),
            my_deck_code: String::new(),
            my_deck_remaining: Vec::new(),
            deck_order: Vec::new(),
            current_choices: Vec::new(),
            deck_wr: (0, 0),
            matchup_wr: (0, 0),
            my_inserts: Default::default(),
            opp_inserts: Default::default(),
            my_deck_count: 0,
            my_deck_curve: [0; 8],
            my_graveyard: Vec::new(),
            opp_graveyard: Vec::new(),
            my_played_cards: Vec::new(),
            opp_played_cards: Vec::new(),
            opponent: Default::default(),
            opp_deck_count: 0,
            opp_secrets: Vec::new(),
            arena_draft: ArenaDraftState::default(),
            bg_tier: 1,
            bg_gold: 3,
            bg_triples: 0,
            bg_shop: Vec::new(),
            bg_opponents: Vec::new(),
            bg_current_opponent: String::new(),
            known_decks: Vec::new(),
            quests: Vec::new(),
            log_status: "尚未检测到活跃炉石日志".to_string(),
            updated_at: Local::now().format("%H:%M:%S").to_string(),
        }
    }
}

/// 玩家实体核心计数状态
#[derive(Debug, Clone, Default)]
pub struct PlayerMeta {
    pub locked: i32,
    pub entity_id: i32,
    pub player_id: i32,
    pub name: String,
    pub hero_entity_id: i32,
    pub resources: i32,
    pub max_resources: i32,
    pub resources_used: i32,
    pub temp_resources: i32,
    pub current_player: bool,
    pub playstate: String,
    pub tech_level: i32,
    pub triples: i32,
}

/// 实时对局状态机管理器（由 Power.log / Arena.log / LoadingScreen.log 驱动）
pub struct GameTracker {
    pub timing: crate::match_info::Timing,
    pub secret_checks: crate::secrets::Checks,
    pub mode: GameMode,
    pub mode_detail: String,
    pub is_demo: bool,
    pub game_entity_id: i32,
    pub turn: i32,
    pub step: String,
    pub local_player_id: i32,
    pub local_hand_confirmed: bool,
    pub mulligan_submitted: bool,
    pub counts: HashMap<i32, Counters>,
    pub opponent: crate::opponent::History,
    pub unseen_plays: HashMap<i32, i32>,
    pub keep_trade_order: bool,
    pub deck_order: crate::deck_order::Order,
    pub deck_events: crate::deck_events::History,
    // 按最后一次出牌倒序，与随从死亡、回手和控制权变化无关。
    played_cards: Vec<DeckCardView>,
    pub reading_match_deck: bool,
    pub queued_deck: Option<DecodedDeck>,
    match_deck: Option<DecodedDeck>,

    pub players: HashMap<i32, PlayerMeta>,    // key: player_id (1 or 2)
    pub player_by_entity: HashMap<i32, i32>,  // entity_id -> player_id
    pub player_by_name: HashMap<String, i32>, // name -> player_id
    pub entities: HashMap<i32, Entity>,

    /// 用户主动粘贴或由竞技场选牌同步的基准完整牌库（CardID -> 初始张数）
    pub imported_deck_name: String,
    pub imported_deck_code: String,
    pub imported_deck_cards: HashMap<String, u32>,

    /// 记录对手每个奥秘对应的可能列表
    pub secret_candidates: HashMap<i32, ActiveSecret>,

    /// 酒馆战棋对手快照（按英雄 CardID 索引）
    pub bg_opponents: HashMap<String, BgOpponentSnapshot>,
    pub bg_current_opponent_name: String,

    /// 竞技场 3 选 1 选牌状态
    pub arena_draft: ArenaDraftState,

    /// 从 Decks.log 捕获到的用户已保存卡组目录（供手动选择，绝不自动覆盖竞技场套牌）
    pub known_decks: Vec<DecodedDeck>,
    pub pending_deck_name: String,

    /// 每日/每周任务进度（会随对局实时累加）
    pub quests: Vec<QuestItem>,
    pub quests_dirty: bool,
    pub game_finished_recorded: bool,
    pub pending_match_records: Vec<crate::history::MatchRecord>,

    pub log_status: String,
}

impl GameTracker {
    pub fn new(quests: Vec<QuestItem>) -> Self {
        Self {
            timing: Default::default(),
            secret_checks: Default::default(),
            mode: GameMode::Idle,
            mode_detail: "等待炉石对局或演示启动".to_string(),
            is_demo: false,
            game_entity_id: 1,
            turn: 0,
            step: String::new(),
            local_player_id: 1,
            local_hand_confirmed: false,
            mulligan_submitted: false,
            counts: HashMap::new(),
            opponent: Default::default(),
            unseen_plays: HashMap::new(),
            keep_trade_order: false,
            deck_order: Default::default(),
            deck_events: Default::default(),
            played_cards: Vec::new(),
            reading_match_deck: false,
            queued_deck: None,
            match_deck: None,
            players: HashMap::new(),
            player_by_entity: HashMap::new(),
            player_by_name: HashMap::new(),
            entities: HashMap::new(),
            imported_deck_name: String::new(),
            imported_deck_code: String::new(),
            imported_deck_cards: HashMap::new(),
            secret_candidates: HashMap::new(),
            bg_opponents: HashMap::new(),
            bg_current_opponent_name: String::new(),
            arena_draft: ArenaDraftState::default(),
            known_decks: Vec::new(),
            pending_deck_name: String::new(),
            quests,
            quests_dirty: false,
            game_finished_recorded: false,
            pending_match_records: Vec::new(),
            log_status: "日志监听已就绪，等待进入炉石对局".to_string(),
        }
    }

    /// 新建一局游戏时重置牌桌实体，保留已导入卡组、竞技场选牌与任务列表
    pub fn reset_match(&mut self) {
        self.timing = Default::default();
        self.secret_checks = Default::default();
        self.game_entity_id = 1;
        self.turn = 0;
        self.step.clear();
        self.local_player_id = 1;
        self.local_hand_confirmed = false;
        self.mulligan_submitted = false;
        self.counts.clear();
        self.unseen_plays.clear();
        self.deck_order = Default::default();
        self.deck_events = Default::default();
        self.opponent = Default::default();
        self.played_cards.clear();
        self.match_deck = self.queued_deck.take();
        self.players.clear();
        self.player_by_entity.clear();
        self.player_by_name.clear();
        self.entities.clear();
        self.secret_candidates.clear();
        self.bg_opponents.clear();
        self.bg_current_opponent_name.clear();
        self.game_finished_recorded = false;
        if self.mode == GameMode::Idle || self.mode == GameMode::ArenaDraft {
            self.mode = GameMode::Constructed;
            self.mode_detail = "传统对战".to_string();
        }
    }

    /// 导入炉石卡组代码作为己方基准牌库，实现未抽到的牌也能准确记牌和算概率
    pub fn apply_imported_deck(&mut self, deck: &DecodedDeck) {
        self.match_deck = None;
        self.imported_deck_name = deck.name.clone();
        self.imported_deck_code = deck.code.clone();
        self.imported_deck_cards.clear();
        for entry in &deck.cards {
            *self.imported_deck_cards.entry(entry.card.id.clone()).or_insert(0) += entry.count;
        }
    }

    /// 新会话不沿用上一轮牌桌与选牌，保留用户导入的构筑卡组及任务。
    pub fn leave_game(&mut self) {
        self.reset_match();
        self.mode = GameMode::Idle;
        self.mode_detail = "等待炉石".into();
        self.log_status = "等待当前炉石会话的日志".into();
        self.arena_draft = ArenaDraftState::default();
        self.known_decks.clear();
        self.reading_match_deck = false;
        self.match_deck = None;
        self.queued_deck = None;
        self.pending_deck_name.clear();
    }

    pub fn refresh_arena_cards(&mut self, db: &CardDb) {
        for card in self
            .arena_draft
            .picked_cards
            .iter_mut()
            .chain(&mut self.arena_draft.current_choices)
        {
            if let Some(updated) = db.get_by_id(&card.id) {
                *card = updated;
            }
        }
        self.arena_draft.recompute_curve();
    }

    /// 设置竞技场当前 3 选 1 候选卡
    pub fn set_arena_choices(&mut self, hero_class: &str, choices: Vec<Card>, note: String) {
        self.mode = GameMode::ArenaDraft;
        self.mode_detail = "竞技场 3 选 1 选牌中".to_string();
        if !hero_class.is_empty() {
            self.arena_draft.hero_class = hero_class.to_uppercase();
            self.arena_draft.hero_name = class_cn(hero_class).to_string();
        }
        self.arena_draft.clear_offers();
        self.arena_draft.current_choices = choices;
        self.arena_draft.ocr_note = note;
        self.arena_draft.recompute_curve();
    }

    /// 竞技场记录选定一张卡牌
    pub fn pick_arena_card(&mut self, card: Card) {
        self.mode = GameMode::ArenaDraft;
        if self.arena_draft.hero_class.is_empty() && card.card_class != "NEUTRAL" {
            self.arena_draft.hero_class = card.card_class.clone();
            self.arena_draft.hero_name = class_cn(&card.card_class).to_string();
        }
        self.arena_draft.picked_cards.push(card);
        self.arena_draft.picked_frame = self.arena_draft.choice_frame.take();
        self.arena_draft.clear_offers();
        self.arena_draft.recompute_curve();
    }

    /// 重置当前竞技场选牌进度（新一轮竞技场）
    pub fn reset_arena_draft(&mut self, hero_class: &str) {
        self.arena_draft = ArenaDraftState {
            deck_id: String::new(),
            draft_mode: "DRAFTING".to_string(),
            hero_class: hero_class.to_uppercase(),
            hero_name: class_cn(hero_class).to_string(),
            hero_options: Default::default(),
            hero_rows: Vec::new(),
            picked_cards: Vec::new(),
            current_choices: Vec::new(),
            pending_slots: None,
            choice_frame: None,
            picked_frame: None,
            team_preview: false,
            team_clicks: Vec::new(),
            pick_number: 1,
            deck_curve: [0; 8],
            ocr_note: "已开始新一轮竞技场选牌，可按 Ctrl+Shift+S 自动识卡或手动搜索 3 张候选卡".to_string(),
        };
        self.mode = GameMode::ArenaDraft;
        self.mode_detail = "竞技场 3 选 1 选牌中".to_string();
    }

    /// 响应 Arena.log 推送完整套牌列表起点（DraftManager.OnChoicesAndContents）
    pub fn begin_arena_deck_sync(&mut self, deck_id: &str, hero_class: &str) {
        self.arena_draft = ArenaDraftState {
            deck_id: deck_id.to_string(),
            ..Default::default()
        };
        if !hero_class.is_empty() {
            self.arena_draft.hero_class = hero_class.to_uppercase();
            self.arena_draft.hero_name = class_cn(hero_class).to_string();
        }
        self.arena_draft.picked_cards.clear();
        self.arena_draft.recompute_curve();
        self.mode = GameMode::ArenaDraft;
    }

    /// 添加一张从 Arena.log 读取到的真实竞技场套牌单卡
    pub fn push_arena_deck_card(&mut self, card: Card) {
        self.arena_draft.picked_cards.push(card);
        self.arena_draft.recompute_curve();
    }

    /// 记录从 Decks.log 发现的已保存卡组到目录（不强行覆盖当前竞技场套牌）
    pub fn upsert_known_deck(&mut self, deck: DecodedDeck) {
        if let Some(pos) = self.known_decks.iter().position(|d| d.code == deck.code) {
            self.known_decks[pos] = deck;
        } else {
            self.known_decks.push(deck);
        }
    }

    /// 当对手挂上奥秘时，初始化该职业候选奥秘池
    pub fn on_opponent_secret_played(&mut self, entity_id: i32, class_id: &str, db: &CardDb) {
        let mut names: Vec<String> = db
            .mode_secrets(class_id, self.mode == GameMode::ArenaMatch, &self.opponent.format)
            .into_iter()
            .map(|c| c.name)
            .collect();
        if names.is_empty() {
            names.push(format!("{}未知奥秘", class_cn(class_id)));
        }
        self.secret_candidates.insert(
            entity_id,
            ActiveSecret {
                entity_id,
                class_id: class_id.to_string(),
                played_turn: self.turn,
                possible_names: names,
            },
        );
    }

    /// 当己方打出一张牌时，自动推进匹配的每日/每周任务进度
    pub fn record_local_card_played(&mut self, entity: &Entity) {
        let mut card = DeckCardView::from(entity);
        card.created = entity.extra_copy() || entity.is_coin();
        if let Some(index) = self
            .played_cards
            .iter()
            .position(|c| c.card_id == entity.card_id && c.created == card.created)
        {
            card.total += self.played_cards.remove(index).total;
            card.remaining = card.total;
        }
        self.played_cards.insert(0, card);
        if self.is_demo {
            return;
        }
        let my_class = self.local_hero_class();
        for q in &mut self.quests {
            if q.completed {
                continue;
            }
            if !q.class_filter.is_empty() && !q.class_filter.eq_ignore_ascii_case(&my_class) {
                continue;
            }
            let hit = match q.quest_type.as_str() {
                "play_spells" => entity.card_type == "SPELL",
                "play_minions" => entity.card_type == "MINION",
                "play_battlecry" => entity.battlecry,
                "play_deathrattle" => entity.deathrattle,
                "play_cards" => true,
                _ => false,
            };
            if hit {
                q.current = (q.current + 1).min(q.target);
                if q.current >= q.target {
                    q.completed = true;
                }
                self.quests_dirty = true;
            }
        }
    }

    /// 对局结束时推进胜场/场次类任务
    pub fn record_match_finished(&mut self, won: bool) {
        if self.is_demo || self.game_finished_recorded {
            return;
        }
        self.game_finished_recorded = true;
        let my_class = self.local_hero_class();
        if matches!(self.mode, GameMode::Constructed | GameMode::ArenaMatch) && !my_class.is_empty() {
            let opp_id = if self.local_player_id == 1 { 2 } else { 1 };
            let opp_class = self
                .players
                .get(&opp_id)
                .and_then(|p| self.entities.get(&p.hero_entity_id))
                .map(|h| h.card_class.clone())
                .unwrap_or_default();
            let (deck_name, deck_code) = if self.mode == GameMode::ArenaMatch {
                (format!("竞技场 · {}", self.arena_draft.hero_name), String::new())
            } else if let Some(d) = &self.match_deck {
                (d.name.clone(), d.code.clone())
            } else {
                (self.imported_deck_name.clone(), self.imported_deck_code.clone())
            };
            let duration_secs = self
                .timing
                .game
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0);
            self.pending_match_records.push(crate::history::MatchRecord {
                timestamp: Local::now().timestamp(),
                mode: if self.timing.game_type.is_empty() {
                    format!("{:?}", self.mode)
                } else {
                    self.timing.game_type.clone()
                },
                my_class: my_class.clone(),
                opp_class,
                deck_name,
                deck_code,
                won,
                duration_secs,
            });
        }
        for q in &mut self.quests {
            if q.completed {
                continue;
            }
            if !q.class_filter.is_empty() && !q.class_filter.eq_ignore_ascii_case(&my_class) {
                continue;
            }
            let hit = match q.quest_type.as_str() {
                "play_games" => true,
                "win_games" => won,
                "arena_games" => self.mode == GameMode::ArenaMatch,
                "bg_top4" => self.mode == GameMode::Battlegrounds && won,
                _ => false,
            };
            if hit {
                q.current = (q.current + 1).min(q.target);
                if q.current >= q.target {
                    q.completed = true;
                }
                self.quests_dirty = true;
            }
        }
    }

    /// 酒馆战棋记录当前对手战斗场面快照
    pub fn snapshot_bg_opponent(&mut self) {
        if self.mode != GameMode::Battlegrounds {
            return;
        }
        let opp_id = if self.local_player_id == 1 { 2 } else { 1 };
        let opp_hero = self
            .players
            .get(&opp_id)
            .and_then(|p| self.entities.get(&p.hero_entity_id))
            .cloned();

        let Some(hero) = opp_hero else {
            return;
        };
        if hero.card_id.is_empty() || hero.name.contains("调酒师") || hero.card_id.contains("Bartender") {
            return;
        }

        let mut board: Vec<BgMinionSnap> = self
            .entities
            .values()
            .filter(|e| e.controller == opp_id && e.zone == "PLAY" && e.card_type == "MINION")
            .map(|e| {
                let mut kw = Vec::new();
                if e.divine_shield {
                    kw.push("圣盾".to_string());
                }
                if e.taunt {
                    kw.push("嘲讽".to_string());
                }
                if e.poisonous {
                    kw.push("剧毒".to_string());
                }
                if e.reborn {
                    kw.push("复生".to_string());
                }
                if e.windfury {
                    kw.push("风怒".to_string());
                }
                if e.deathrattle {
                    kw.push("亡语".to_string());
                }
                BgMinionSnap {
                    card_id: e.card_id.clone(),
                    name: if e.name.is_empty() {
                        e.card_id.clone()
                    } else {
                        e.name.clone()
                    },
                    attack: e.attack,
                    health: e.remaining_health().max(e.health),
                    tech_level: e.tech_level,
                    race: e.race.clone(),
                    keywords: kw,
                }
            })
            .collect();

        if board.is_empty() {
            return;
        }
        board.sort_by(|a, b| (b.attack + b.health).cmp(&(a.attack + a.health)));

        let mut race_counts: HashMap<&str, usize> = HashMap::new();
        let mut power = 0i32;
        for m in &board {
            power += m.attack + m.health + m.tech_level * 3 + (m.keywords.len() as i32) * 5;
            if !m.race.is_empty() {
                *race_counts.entry(m.race.as_str()).or_insert(0) += 1;
            }
        }
        let dominant_tribe = race_counts
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(r, _)| race_cn(r).to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "混合流".to_string());

        let opp_meta = self.players.get(&opp_id).cloned().unwrap_or_default();
        self.bg_current_opponent_name = hero.name.clone();
        self.bg_opponents.insert(
            hero.card_id.clone(),
            BgOpponentSnapshot {
                hero_card_id: hero.card_id.clone(),
                hero_name: hero.name.clone(),
                health: hero.remaining_health(),
                armor: hero.armor,
                tech_level: opp_meta.tech_level.max(1),
                triples: opp_meta.triples,
                last_seen_turn: self.turn,
                dominant_tribe,
                estimated_power: power,
                last_board: board,
            },
        );
    }

    pub fn local_hero_class(&self) -> String {
        if self.mode == GameMode::ArenaDraft && !self.arena_draft.hero_class.is_empty() {
            return self.arena_draft.hero_class.clone();
        }
        self.players
            .get(&self.local_player_id)
            .and_then(|p| self.entities.get(&p.hero_entity_id))
            .map(|h| h.card_class.clone())
            .unwrap_or_default()
    }

    /// 导出供面板与 Direct2D 悬浮窗使用的完整实时快照
    pub fn snapshot(&self, db: &CardDb) -> GameSnapshot {
        let mut snap = GameSnapshot {
            mode: self.mode,
            mode_detail: self.mode_detail.clone(),
            turn: self.turn,
            step: self.step.clone(),
            is_mulligan: self.step == "BEGIN_MULLIGAN" && !self.mulligan_submitted && self.turn <= 1,
            is_demo: self.is_demo,
            arena_draft: self.arena_draft.clone(),
            known_decks: self.known_decks.clone(),
            quests: self.quests.clone(),
            log_status: self.log_status.clone(),
            updated_at: Local::now().format("%H:%M:%S").to_string(),
            my_deck_name: self.imported_deck_name.clone(),
            my_deck_code: self.imported_deck_code.clone(),
            bg_current_opponent: self.bg_current_opponent_name.clone(),
            ..Default::default()
        };

        let my_id = self.local_player_id;
        let opp_id = if my_id == 1 { 2 } else { 1 };

        snap.my_stats = self.counts.get(&my_id).cloned().unwrap_or_default();
        snap.opp_stats = self.counts.get(&opp_id).cloned().unwrap_or_default();
        if let Some(p) = self.players.get(&my_id) {
            if !p.name.is_empty() {
                snap.my_name = p.name.clone();
            }
            snap.is_my_turn = p.current_player;
            snap.my_max_mana = p.resources;
            snap.my_max_mana_cap = (if p.max_resources > 0 { p.max_resources } else { 10 }).max(p.resources);
            snap.my_mana = p.available();
            snap.bg_tier = p.tech_level.max(1);
            snap.bg_gold = snap.my_mana;
            snap.bg_triples = p.triples;
            if let Some(hero) = self.entities.get(&p.hero_entity_id) {
                snap.my_class = hero.card_class.clone();
                snap.my_class_cn = class_cn(&hero.card_class).to_string();
                snap.my_hero_hp = hero.remaining_health();
                if hero.health > 0 {
                    snap.my_hero_max_hp = hero.health;
                }
                snap.my_hero_armor = hero.armor;
                snap.my_hero_atk = hero.attack;
            }
        }
        if let Some(p) = self.players.get(&opp_id) {
            if !p.name.is_empty() {
                snap.opp_name = p.name.clone();
            }
            snap.opp_max_mana = p.resources;
            snap.opp_max_mana_cap = (if p.max_resources > 0 { p.max_resources } else { 10 }).max(p.resources);
            snap.opp_mana = p.available();
            if let Some(hero) = self.entities.get(&p.hero_entity_id) {
                snap.opp_class = hero.card_class.clone();
                snap.opp_class_cn = class_cn(&hero.card_class).to_string();
                snap.opp_hero_hp = hero.remaining_health();
                if hero.health > 0 {
                    snap.opp_hero_max_hp = hero.health;
                }
                snap.opp_hero_armor = hero.armor;
                snap.opp_hero_atk = hero.attack;
            }
        }

        // 统计实体区域
        let mut my_deck_entities_total = 0i32;
        let mut opp_deck_entities_total = 0i32;
        let mut my_drawn_or_played: HashMap<String, i32> = HashMap::new();
        let mut my_known_in_deck: HashMap<String, i32> = HashMap::new();
        let mut generated_in_deck: HashMap<String, i32> = HashMap::new();
        let mut graves = BTreeMap::new();

        for e in self.entities.values() {
            if snap.in_match()
                && e.zone == "GRAVEYARD"
                && matches!(e.controller, 1 | 2)
                && !e.card_id.is_empty()
                && matches!(
                    e.card_type.as_str(),
                    "MINION" | "SPELL" | "WEAPON" | "LOCATION" | "HERO"
                )
            {
                *graves
                    .entry((
                        e.controller == my_id,
                        e.card_id.as_str(),
                        e.extra_copy() || e.is_coin(),
                    ))
                    .or_insert(0) += 1;
            }
            if e.controller == my_id {
                snap.my_stats.observe_stats(e);
            }
            if e.controller == opp_id {
                snap.opp_stats.observe_stats(e);
            }
            if e.controller == my_id {
                match e.zone.as_str() {
                    "HAND" => snap.my_hand.push(e.clone()),
                    "PLAY" => match e.card_type.as_str() {
                        "MINION" | "LOCATION" => snap.my_board.push(e.clone()),
                        "WEAPON" => snap.my_weapon = Some(e.clone()),
                        "HERO_POWER" => {
                            snap.my_hero_power_name = e.name.clone();
                            snap.my_hero_power_cost = e.cost;
                            snap.my_hero_power_used = e.exhausted;
                        }
                        _ => {}
                    },
                    "DECK" => {
                        my_deck_entities_total += 1;
                        if !e.deck_id().is_empty() {
                            *my_known_in_deck.entry(e.deck_id().to_owned()).or_default() += 1;
                            if e.extra_copy() || e.deck.transformed {
                                *generated_in_deck.entry(e.deck_id().to_owned()).or_default() += 1;
                            }
                        }
                    }
                    _ => {}
                }
                if (e.zone != "DECK" || e.deck.transformed)
                    && !e.extra_copy()
                    && (!e.deck.original.is_empty()
                        || matches!(
                            e.card_type.as_str(),
                            "MINION" | "SPELL" | "WEAPON" | "HERO" | "LOCATION"
                        ))
                {
                    let original = if e.trace.changed {
                        &e.deck.original
                    } else {
                        &e.card_id
                    };
                    if !original.is_empty() && original != "GAME_005" {
                        *my_drawn_or_played.entry(original.clone()).or_default() += 1;
                    }
                }
            } else if e.controller == opp_id {
                if e.trace.original_owner == my_id && !e.trace.generated {
                    let id = if e.trace.changed {
                        &e.deck.original
                    } else {
                        &e.card_id
                    };
                    if !id.is_empty() {
                        *my_drawn_or_played.entry(id.clone()).or_default() += 1;
                    }
                }
                match e.zone.as_str() {
                    "HAND" => snap.opp_hand.push(crate::opponent::hand_card(e, self, db)),
                    "PLAY" => {
                        if matches!(e.card_type.as_str(), "MINION" | "LOCATION") {
                            if self.mode == GameMode::Battlegrounds && snap.is_my_turn {
                                snap.bg_shop.push(e.clone());
                            } else {
                                snap.opp_board.push(e.clone());
                            }
                        }
                    }
                    "DECK" => opp_deck_entities_total += 1,
                    _ => {}
                }
            }
        }

        snap.my_hand.sort_by_key(|e| (e.zone_pos, e.id));
        snap.my_played_cards.clone_from(&self.played_cards);
        snap.my_board.sort_by_key(|e| e.zone_pos);
        snap.opp_board.sort_by_key(|e| e.zone_pos);
        snap.my_stats.board(&snap.my_board);
        snap.opp_stats.board(&snap.opp_board);
        snap.opp_hand.sort_by_key(|e| (e.zone_pos, e.entity_id));
        // 若对手手牌中存在多张来自同一 created_by 实体的衍生牌，按实体号顺序标 1/2/3...
        {
            let mut groups: HashMap<i32, Vec<usize>> = HashMap::new();
            for (idx, h) in snap.opp_hand.iter().enumerate() {
                let creator = self
                    .entities
                    .get(&h.entity_id)
                    .map(|e| e.created_by)
                    .unwrap_or(0);
                if creator > 0 {
                    groups.entry(creator).or_default().push(idx);
                }
            }
            for mut indices in groups.into_values() {
                if indices.len() >= 2 {
                    indices.sort_by_key(|&i| snap.opp_hand[i].entity_id);
                    for (seq, i) in indices.into_iter().enumerate() {
                        snap.opp_hand[i].seq_index = (seq + 1).min(9) as u8;
                    }
                }
            }
        }
        snap.bg_shop.sort_by_key(|e| e.zone_pos);
        snap.my_deck_count = my_deck_entities_total;
        snap.opp_deck_count = opp_deck_entities_total;

        // 构造己方剩余牌库列表（融合导入卡组/竞技场套牌 + 日志中已知牌）
        let mut deck_views: Vec<DeckCardView> = Vec::new();
        // 竞技场与手动导入的构筑卡组各自独立，跨模式时不会互相覆盖。
        let mut match_cards = HashMap::new();
        let baseline = if self.mode == GameMode::ArenaMatch && !self.is_demo {
            for card in &self.arena_draft.picked_cards {
                *match_cards.entry(card.id.clone()).or_insert(0) += 1;
            }
            snap.my_deck_name = format!("竞技场 · {}套牌", self.arena_draft.hero_name);
            if snap.my_class.is_empty() {
                snap.my_class = self.arena_draft.hero_class.clone();
                snap.my_class_cn = self.arena_draft.hero_name.clone();
            }
            &match_cards
        } else if let Some(deck) = self
            .match_deck
            .as_ref()
            .filter(|_| self.mode == GameMode::Constructed && !self.is_demo)
        {
            snap.my_deck_name.clone_from(&deck.name);
            snap.my_deck_code.clone_from(&deck.code);
            for entry in &deck.cards {
                *match_cards.entry(entry.card.id.clone()).or_insert(0) += entry.count;
            }
            &match_cards
        } else {
            &self.imported_deck_cards
        };
        if !baseline.is_empty() {
            let mut total_remaining = 0i32;
            let mut merged: BTreeMap<String, (i32, i32, bool)> = BTreeMap::new();
            for (cid, &init_cnt) in baseline {
                let drawn = *my_drawn_or_played.get(cid).unwrap_or(&0);
                let extra = generated_in_deck.get(cid).copied().unwrap_or(0);
                let rem = ((init_cnt as i32 - drawn).max(0) + extra)
                    .max(my_known_in_deck.get(cid).copied().unwrap_or(0));
                total_remaining += rem;
                merged.insert(
                    cid.clone(),
                    (rem, init_cnt as i32 + extra, extra > 0 && rem == extra),
                );
            }
            for (cid, &extra) in &my_known_in_deck {
                if !merged.contains_key(cid) {
                    total_remaining += extra;
                    merged.insert(cid.clone(), (extra, extra, true));
                }
            }
            // 日志片段可能只含抽入手牌的实体。只有已观察到整副牌时才能据空区域判定疲劳。
            if snap.my_deck_count < total_remaining
                && (self.is_demo
                    || (snap.my_deck_count == 0 && !self.local_hand_confirmed)
                    || self
                        .entities
                        .values()
                        .filter(|e| e.trace.original_owner == my_id)
                        .count()
                        < baseline.values().sum::<u32>() as usize)
            {
                snap.my_deck_count = total_remaining;
            }
            let denom = snap.my_deck_count.max(total_remaining).max(1) as f32;
            for (cid, (rem, tot, created)) in merged {
                let card = db
                    .get_by_id(&cid)
                    .or_else(|| {
                        self.arena_draft
                            .picked_cards
                            .iter()
                            .find(|c| c.id == cid)
                            .cloned()
                    })
                    .unwrap_or_else(|| Card {
                        id: cid.clone(),
                        name: cid.clone(),
                        ..Default::default()
                    });
                if rem > 0 {
                    let c_idx = card.cost.clamp(0, 7) as usize;
                    snap.my_deck_curve[c_idx] += rem as u32;
                }
                deck_views.push(DeckCardView {
                    card_id: cid,
                    name: card.name,
                    cost: card.cost,
                    rarity: card.rarity,
                    card_type: card.card_type,
                    remaining: rem,
                    total: tot,
                    draw_prob_pct: if rem > 0 {
                        (rem as f32 / denom) * 100.0
                    } else {
                        0.0
                    },
                    created,
                    ..Default::default()
                });
            }
        } else {
            // 未导入卡组代码时，展示已观测到的己方卡牌及剩余未知牌数提示
            let denom = snap.my_deck_count.max(1) as f32;
            for (cid, &rem) in &my_known_in_deck {
                let card = db.get_by_id(cid).unwrap_or_else(|| Card {
                    id: cid.clone(),
                    name: cid.clone(),
                    ..Default::default()
                });
                let c_idx = card.cost.clamp(0, 7) as usize;
                snap.my_deck_curve[c_idx] += rem as u32;
                deck_views.push(DeckCardView {
                    card_id: cid.clone(),
                    name: card.name,
                    cost: card.cost,
                    rarity: card.rarity,
                    card_type: card.card_type,
                    remaining: rem,
                    total: rem,
                    draw_prob_pct: (rem as f32 / denom) * 100.0,
                    created: generated_in_deck.get(cid).copied().unwrap_or(0) == rem,
                    ..Default::default()
                });
            }
        }

        deck_views.sort_by(|a, b| {
            (b.remaining > 0)
                .cmp(&(a.remaining > 0))
                .then_with(|| a.cost.cmp(&b.cost))
                .then_with(|| a.name.cmp(&b.name))
        });
        if matches!(self.mode, GameMode::Constructed | GameMode::ArenaMatch) {
            snap.table.spent = deck_views.iter().filter(|c| c.remaining == 0).cloned().collect();
            deck_views.retain(|c| c.remaining > 0 && snap.my_deck_count > 0);
        }
        for c in &deck_views {
            snap.my_stats.note(&c.card_id);
        }
        snap.my_deck_remaining = deck_views;
        self.deck_order.populate(self, &mut snap);
        self.deck_events.populate(self, &mut snap, db);
        self.populate_table(&mut snap, db);

        // 墓地按当前实体归属聚合，离开墓地后随下一次快照移除。
        for ((ours, id, generated), n) in graves {
            let rows = if ours {
                &mut snap.my_graveyard
            } else {
                &mut snap.opp_graveyard
            };
            let card = db.get_by_id(id).unwrap_or_else(|| Card {
                id: id.into(),
                name: id.into(),
                ..Default::default()
            });
            rows.push(crate::opponent::row(card, n, generated));
        }
        for rows in [&mut snap.my_graveyard, &mut snap.opp_graveyard] {
            rows.sort_by(|a, b| (a.cost, &a.name, a.created).cmp(&(b.cost, &b.name, b.created)));
        }

        self.opponent.populate(&mut snap, opp_id, db);
        self.populate_runes(&mut snap, db, baseline);

        // 活跃敌方奥秘（仅保留仍在 SECRET 区的实体）
        let active_secrets: Vec<ActiveSecret> = self
            .secret_candidates
            .values()
            .filter(|s| {
                self.entities
                    .get(&s.entity_id)
                    .map(|e| e.zone == "SECRET" && !e.entry.objective && e.controller == opp_id)
                    .unwrap_or(false)
            })
            .map(|s| {
                let mut visible = s.clone();
                let e = &self.entities[&s.entity_id];
                if let Some(c) = db.get_by_id(&e.card_id).filter(|c| c.has_mechanic("SECRET")) {
                    visible.class_id = c.card_class;
                    visible.possible_names = vec![c.name];
                }
                visible
            })
            .collect();
        snap.opp_secrets = active_secrets;
        snap.opp_secrets.sort_by_key(|s| (s.played_turn, s.entity_id));

        // 竞技场选牌/大厅阶段：右侧悬浮窗直接实时展示已选真实竞技场套牌、职业色与法力曲线
        if self.mode == GameMode::ArenaDraft {
            snap.turn = 0;
            snap.is_my_turn = false;
            snap.my_hand.clear();
            snap.my_class = self.arena_draft.hero_class.clone();
            snap.my_class_cn = self.arena_draft.hero_name.clone();
            snap.my_deck_name = format!(
                "竞技场 · {}{}",
                snap.my_class_cn,
                if self.arena_draft.draft_mode == "DRAFTING" {
                    "选牌"
                } else {
                    "套牌"
                }
            );
            if self.arena_draft.counts_pending() {
                snap.mode_detail = "竞技场大厅 · 等待完整套牌代码".into();
            }
            snap.my_deck_count = self.arena_draft.picked_cards.len() as i32;
            snap.my_deck_curve = self.arena_draft.deck_curve;
            let total_n = snap.my_deck_count.max(1) as f32;
            let mut grouped: BTreeMap<String, (Card, i32)> = BTreeMap::new();
            for c in &self.arena_draft.picked_cards {
                grouped
                    .entry(c.id.clone())
                    .and_modify(|(_, cnt)| *cnt += 1)
                    .or_insert_with(|| (c.clone(), 1));
            }
            let mut arena_views: Vec<DeckCardView> = grouped
                .into_values()
                .map(|(c, cnt)| DeckCardView {
                    card_id: c.id,
                    name: c.name,
                    cost: c.cost,
                    rarity: c.rarity,
                    card_type: c.card_type,
                    remaining: cnt,
                    total: cnt,
                    draw_prob_pct: (cnt as f32 / total_n) * 100.0,
                    created: false,
                    ..Default::default()
                })
                .collect();
            arena_views.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
            snap.my_deck_remaining = arena_views;
        }

        // 酒馆战棋对手快照排序
        let mut bg_opps: Vec<BgOpponentSnapshot> = self.bg_opponents.values().cloned().collect();
        bg_opps.sort_by(|a, b| b.last_seen_turn.cmp(&a.last_seen_turn));
        snap.bg_opponents = bg_opps;

        snap
    }
}
