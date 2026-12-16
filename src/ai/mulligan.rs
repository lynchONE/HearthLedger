//! 对整手牌一起判断，选牌热度不能作为开局留牌率使用。
use super::{AdviceLevel, AiAdvice, MulliganTip};
use crate::gamestate::{Entity, GameSnapshot};

fn is_body(c: &Entity) -> bool {
    matches!(c.card_type.as_str(), "MINION" | "LOCATION")
        || (c.card_type == "SPELL" && c.text.contains("召唤") && !c.text.contains("亡语") && !c.secret)
}

fn needs_target(c: &Entity) -> bool {
    c.card_id == "TIME_EVENT_997"
        || c.text.contains("重新开启一个地标")
        || (c.card_type == "SPELL" && (c.text.contains("使一个友方随从") || c.text.contains("使你的武器")))
}

fn is_removal(c: &Entity) -> bool {
    c.card_type == "SPELL" && (c.text.contains("造成") && c.text.contains("伤害") || c.text.contains("消灭"))
}

pub(super) fn evaluate(s: &GameSnapshot) -> AiAdvice {
    if s.opening_count() == 0 {
        return AiAdvice {
            headline: "正在读取起始手牌".into(),
            summary: String::new(),
            steps: vec![],
            ..Default::default()
        };
    }
    let cards: Vec<_> = s.opening_cards().collect();
    let coin = cards.len() == 4 || s.my_hand.iter().any(|c| c.is_coin());
    let early = cards
        .iter()
        .any(|c| c.cost <= 2 && is_body(c) && !needs_target(c));
    let two = cards
        .iter()
        .any(|c| c.cost == 2 && is_body(c) && !needs_target(c));
    let one_drops: i32 = s
        .my_deck_remaining
        .iter()
        .filter(|c| c.cost == 1 && c.card_type == "MINION")
        .map(|c| c.remaining)
        .sum();
    let fast = matches!(
        s.opp_class.as_str(),
        "HUNTER" | "DEMONHUNTER" | "PALADIN" | "SHAMAN"
    );
    let rod =
        |c: &Entity| c.card_id == "VAC_960" || c.text.contains("从你的牌库中召唤一个法力值消耗为（1）的随从");
    // 三费至多占一个位置。优先能主动抢回场面的单卡。
    let best_three = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| c.cost == 3 && !needs_target(c))
        .filter_map(|(i, c)| {
            let priority = if rod(c) {
                if one_drops > 0 {
                    9
                } else {
                    return None;
                }
            } else if c.text.contains("攻击错误") || c.cant_attack {
                return None;
            } else if c.rush || c.card_type == "WEAPON" && c.attack >= 2 {
                7
            } else if is_body(c) && (two || coin || early) {
                5 + i32::from(c.taunt || c.divine_shield)
            } else if is_removal(c) && (coin || early) && fast {
                4
            } else {
                return None;
            };
            Some((priority, std::cmp::Reverse(i)))
        })
        .max()
        .map(|(_, i)| i.0);
    let mut tips: Vec<MulliganTip> = vec![];
    for (i, c) in cards.iter().enumerate() {
        let duplicate = tips.iter().any(|t| t.keep == Some(true) && t.card_name == c.name);
        let already_removed = cards[..i]
            .iter()
            .zip(&tips)
            .any(|(p, t)| t.keep == Some(true) && is_removal(p));
        let (keep, reason) = if c.name.is_empty() || c.card_type.is_empty() {
            (None, "资料不足，暂不判断")
        } else if duplicate && !(is_body(c) && c.cost <= 2 && !c.secret) {
            (Some(false), "已留一张，补其他费用")
        } else if c.cost >= 4 {
            (Some(false), "费用偏高，先找低费牌")
        } else if needs_target(c) {
            (
                Some(false),
                if c.text.contains("地标") {
                    "需先有可重开的地标"
                } else {
                    "需要先有配合目标"
                },
            )
        } else if c.cost == 3 {
            if rod(c) && one_drops == 0 {
                (Some(false), "未确认牌库有一费随从")
            } else if best_three == Some(i) {
                (
                    Some(true),
                    if rod(c) {
                        "攻击后可拉一费随从"
                    } else if coin && !two {
                        "可用硬币提前一回合"
                    } else if c.rush || is_removal(c) || c.card_type == "WEAPON" {
                        "三费可解场"
                    } else {
                        "衔接前期站场"
                    },
                )
            } else if c.text.contains("攻击错误") {
                (Some(false), "攻击不稳，找一二费牌")
            } else if best_three.is_some() {
                (Some(false), "已留三费，补低费牌")
            } else {
                (Some(false), "先补一二费节奏")
            }
        } else if is_body(c) {
            (
                Some(true),
                if c.cost <= 1 {
                    "首回合即可铺场"
                } else {
                    "二费可以站场"
                },
            )
        } else if c.card_type == "WEAPON" && c.attack > 0 {
            (Some(true), "前期可主动解场")
        } else if is_removal(c) && !already_removed && (fast || early || coin) {
            (
                Some(true),
                if fast {
                    "防对手前期铺场"
                } else {
                    "留一张低费解场"
                },
            )
        } else if c.cost <= 1
            && (c.text.contains("任务") || c.text.contains("发现") || c.text.contains("抽一张"))
        {
            (Some(true), "低费可提前展开")
        } else {
            (Some(false), "优先找能站场的牌")
        };
        tips.push(MulliganTip {
            card_name: if c.name.is_empty() {
                format!("第 {} 张", i + 1)
            } else {
                c.name.clone()
            },
            cost: c.cost,
            keep,
            reason: reason.into(),
        });
    }
    let keep: Vec<_> = tips
        .iter()
        .filter(|t| t.keep == Some(true))
        .map(|t| t.card_name.as_str())
        .collect();
    let headline = if !keep.is_empty() {
        format!("建议保留 {}", keep.join("、"))
    } else if tips.iter().all(|t| t.keep == Some(false)) {
        "建议全换，找一二费牌".into()
    } else {
        "起手留牌参考".into()
    };
    let steps = tips
        .iter()
        .map(|t| format!("{} · {}　{}", t.label(), t.card_name, t.reason))
        .collect();
    AiAdvice {
        headline,
        summary: format!("{} · 根据手牌和套牌曲线推算", if coin { "后手" } else { "先手" }),
        level: AdviceLevel::High,
        steps,
        mulligan_tips: tips,
        ..Default::default()
    }
}
impl MulliganTip {
    pub fn label(&self) -> &'static str {
        match self.keep {
            Some(true) => "保留",
            Some(false) => "换掉",
            None => "待定",
        }
    }
}
