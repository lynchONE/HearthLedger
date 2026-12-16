pub mod arena;
pub mod llm;
mod mulligan;
pub mod picks;

use crate::carddb::Card;
use crate::gamestate::{GameMode, GameSnapshot};
use serde::Serialize;

/// 建议紧急度/高亮等级
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AdviceLevel {
    High, // 选牌与起手标记（翠绿高亮）
    Info, // 待机/说明
}

/// 起手留牌单卡建议
#[derive(Debug, Clone, Serialize)]
pub struct MulliganTip {
    pub card_name: String,
    pub cost: i32,
    pub keep: Option<bool>,
    pub reason: String,
}

/// 竞技场 3 选 1 单张候选卡选取统计
#[derive(Debug, Clone, Serialize)]
pub struct ArenaPick {
    pub slot: usize,
    pub card: Card,
    pub counts: Option<picks::Counts>,
    pub class_counts: Option<picks::Counts>,
    pub recommended: bool,
}

/// 竞技场选牌统计和起手标记。
#[derive(Debug, Clone, Serialize)]
pub struct AiAdvice {
    pub headline: String,
    pub level: AdviceLevel,
    pub summary: String,
    pub steps: Vec<String>,
    pub mulligan_tips: Vec<MulliganTip>,
    pub arena_picks: Vec<ArenaPick>,
}

impl Default for AiAdvice {
    fn default() -> Self {
        Self {
            headline: String::new(),
            level: AdviceLevel::Info,
            summary: String::new(),
            steps: Vec::new(),
            mulligan_tips: Vec::new(),
            arena_picks: Vec::new(),
        }
    }
}

pub fn card_hints(snap: &GameSnapshot, stats: &picks::PickStats) -> AiAdvice {
    match snap.mode {
        GameMode::Constructed | GameMode::ArenaMatch if snap.is_mulligan => {
            mulligan::evaluate(snap)
        }
        GameMode::ArenaDraft => arena::evaluate_with_stats(snap, stats),
        _ => AiAdvice::default(),
    }
}
