use crate::ai::{AdviceLevel, AiAdvice};
use crate::carddb::race_cn;
use crate::gamestate::GameSnapshot;
use std::collections::HashMap;

/// 评估酒馆战棋实时局势：三连机会检测、升本节奏、流派方向与对手上次阵容战力对比
pub fn evaluate_battlegrounds(snap: &GameSnapshot) -> AiAdvice {
    let mut steps = Vec::new();
    let mut level = AdviceLevel::Normal;
    let mut headline = format!(
        "酒馆战棋 · 第 {} 回合（{} 本 · 铸币 {}）",
        snap.turn.max(1),
        snap.bg_tier,
        snap.bg_gold
    );

    // 1. 统计我方场面+手牌随从数量，精确检测酒馆商店是否刷出三连！
    let mut owned_counts: HashMap<String, (String, usize)> = HashMap::new();
    for m in snap.my_board.iter().chain(snap.my_hand.iter()) {
        if m.card_type == "MINION" && !m.card_id.is_empty() {
            let entry = owned_counts
                .entry(m.card_id.clone())
                .or_insert_with(|| (m.name.clone(), 0));
            entry.1 += 1;
        }
    }

    let mut triples_found = Vec::new();
    for shop_minion in &snap.bg_shop {
        if let Some((name, cnt)) = owned_counts.get(&shop_minion.card_id) {
            if *cnt >= 2 && !triples_found.contains(name) {
                triples_found.push(name.clone());
            }
        }
    }
    if !triples_found.is_empty() {
        level = AdviceLevel::High;
        headline = format!("⚡ 发现三连机会：【{}】！", triples_found.join("、"));
        steps.push(format!(
            "酒馆中出现第 3 张【{}】！当前 {} 本，建议结合血量决定直接三连碰 {} 本核心，或锁店下回合升本再碰。",
            triples_found.join("、"),
            snap.bg_tier,
            (snap.bg_tier + 1).min(6)
        ));
    }

    // 2. 分析我方流派方向与战力估算
    let mut race_counts: HashMap<&str, usize> = HashMap::new();
    let mut my_power = 0i32;
    for m in &snap.my_board {
        my_power += m.attack + m.remaining_health() + m.tech_level * 3;
        if m.divine_shield {
            my_power += 8;
        }
        if m.reborn || m.poisonous || m.windfury {
            my_power += 6;
        }
        if !m.race.is_empty() {
            *race_counts.entry(m.race.as_str()).or_insert(0) += 1;
        }
    }

    let main_tribe = race_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(r, c)| (race_cn(r), c))
        .filter(|(n, _)| !n.is_empty());

    if let Some((tribe_name, cnt)) = main_tribe {
        steps.push(format!(
            "当前主力流派偏向【{}】（场上 {} 个），优先寻找对应体系核心与圣盾/成长组件。",
            tribe_name, cnt
        ));
    } else {
        steps.push("当前尚未定型流派，优先拿高身材战力随从稳血，再结合 4~5 本核心转型。".to_string());
    }

    // 3. 商店高价值核心随从提示
    for s in &snap.bg_shop {
        if matches!(
            s.card_id.as_str(),
            "BG_LOE_077" | "BG26_888" | "BGS_041" | "BGS_021" | "BGS_120" | "BGS_080" | "BG25_008"
        ) {
            steps.push(format!(
                "商店刷出关键体系核心：【{}】({}星) — {}",
                s.name, s.tech_level, s.text
            ));
        }
    }

    // 4. 常规升本节奏参考
    let tier_tip = match (snap.turn, snap.bg_tier) {
        (2, 1) => "标准节奏：第 2 回合（4 铸币）通常直接升 2 本。",
        (4..=5, 2) => "标准节奏：当前可考虑卖一升 3 本或稳战力过渡。",
        (6..=7, 3) => "中期节奏：血量健康（>20）建议升 4 本找核心与三连碰 5。",
        (8..=9, 4) => {
            if snap.my_hero_hp + snap.my_hero_armor >= 20 {
                "血量健康，可把握三连或空窗回合升 5 本寻找体系大核。"
            } else {
                "血量偏紧张，优先留在 4 本刷战力与圣盾/嘲讽稳血保前四。"
            }
        }
        _ => "根据血量与下轮对手战力灵活权衡升本与刷战力。",
    };
    steps.push(tier_tip.to_string());

    // 5. 结合左侧快照对比当前/最近对手战力
    if let Some(opp) = snap
        .bg_opponents
        .iter()
        .find(|o| o.hero_name == snap.bg_current_opponent)
        .or_else(|| snap.bg_opponents.first())
    {
        let diff = my_power - opp.estimated_power;
        let cmp_text = if diff >= 15 {
            "我方纸面战力领先，可偏贪升本/留对子"
        } else if diff <= -15 {
            "对手上次阵容战力较强，本回合建议补充即时战力防暴毙"
        } else {
            "双方战力接近，站位注意防狂战斧与破圣盾"
        };
        steps.push(format!(
            "对手情报【{}】({}本 · {}流 · 估测战力 {} vs 我方 {})：{}",
            opp.hero_name, opp.tech_level, opp.dominant_tribe, opp.estimated_power, my_power, cmp_text
        ));
    }

    let summary = format!(
        "英雄血甲 {}+{} | 估测战力 {} | 已三连 {} 次 | 已记录 {} 位对手阵容",
        snap.my_hero_hp,
        snap.my_hero_armor,
        my_power,
        snap.bg_triples,
        snap.bg_opponents.len()
    );

    AiAdvice {
        headline,
        level,
        summary,
        steps,
        mulligan_tips: Vec::new(),
        arena_picks: Vec::new(),
        llm_status: String::new(),
        llm_analysis: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carddb::CardDb;
    use crate::gamestate::GameTracker;
    use crate::logwatch::load_demo_scenario;
    use std::fs;

    #[test]
    fn test_battlegrounds_triple_and_opponent_advice() {
        let tmp = std::env::temp_dir().join("hearthledger_bg_ai_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);
        let mut tracker = GameTracker::new(Vec::new());
        load_demo_scenario("battlegrounds", &mut tracker, &db);
        let snap = tracker.snapshot(&db);
        let advice = evaluate_battlegrounds(&snap);

        assert_eq!(advice.level, AdviceLevel::High);
        assert!(advice.headline.contains("三连"));
        assert!(advice.headline.contains("偏折机器人"));
        assert!(advice.steps.iter().any(|s| s.contains("雷诺·杰克逊")));
    }
}
