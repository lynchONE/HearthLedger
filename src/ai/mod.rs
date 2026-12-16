pub mod arena;
pub mod battlegrounds;
pub mod constructed;
pub mod llm;
mod mulligan;
pub mod picks;

use crate::carddb::Card;
use crate::gamestate::{GameMode, GameSnapshot};
use serde::Serialize;

/// 建议紧急度/高亮等级
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AdviceLevel {
    Lethal, // 发现斩杀（金红高亮）
    High,   // 重要提示/三连/强推选牌（翠绿高亮）
    Normal, // 常规战术建议（蓝金）
    Info,   // 待机/说明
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

/// 统一 AI 辅助决策输出（供选牌、留换提示与控制面板展示）
#[derive(Debug, Clone, Serialize)]
pub struct AiAdvice {
    pub headline: String,
    pub level: AdviceLevel,
    pub summary: String,
    pub steps: Vec<String>,
    pub mulligan_tips: Vec<MulliganTip>,
    pub arena_picks: Vec<ArenaPick>,
    pub llm_status: String,
    pub llm_analysis: String,
}

impl Default for AiAdvice {
    fn default() -> Self {
        Self {
            headline: "HearthLedger AI 参谋已就绪".to_string(),
            level: AdviceLevel::Info,
            summary: "等待炉石对局或可在控制面板切换三大模式演示体验".to_string(),
            steps: vec![
                "快捷键 Ctrl+Shift+H 显示/隐藏悬浮窗 · Ctrl+Shift+T 切换鼠标穿透".to_string(),
                "竞技场选牌按 Ctrl+Shift+S 一键离线 OCR 识卡查看选取率 · Ctrl+Shift+A 大模型深度分析"
                    .to_string(),
            ],
            mulligan_tips: Vec::new(),
            arena_picks: Vec::new(),
            llm_status: "未触发".to_string(),
            llm_analysis: String::new(),
        }
    }
}

/// 毫秒级本地启发式引擎入口：根据当前游戏模式路由至对应算法模块
pub fn evaluate_local(snap: &GameSnapshot, prev_llm_status: &str, prev_llm_text: &str) -> AiAdvice {
    evaluate_with_stats(snap, prev_llm_status, prev_llm_text, &picks::PickStats::default())
}
pub fn evaluate_with_stats(
    snap: &GameSnapshot,
    prev_llm_status: &str,
    prev_llm_text: &str,
    stats: &picks::PickStats,
) -> AiAdvice {
    let mut advice = match snap.mode {
        GameMode::Idle => AiAdvice::default(),
        GameMode::Constructed | GameMode::ArenaMatch => constructed::evaluate_match(snap),
        GameMode::ArenaDraft => arena::evaluate_with_stats(snap, stats),
        GameMode::Battlegrounds => battlegrounds::evaluate_battlegrounds(snap),
    };
    advice.llm_status = if prev_llm_status.is_empty() {
        "未触发（按 Ctrl+Shift+A 调用）".to_string()
    } else {
        prev_llm_status.to_string()
    };
    advice.llm_analysis = prev_llm_text.to_string();
    advice
}
