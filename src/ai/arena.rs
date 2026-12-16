use crate::ai::picks::{Counts, PickStats};
use crate::ai::{AdviceLevel, AiAdvice, ArenaPick};
use crate::carddb::Card;
use crate::gamestate::GameSnapshot;

fn leaders(
    picks: &[ArenaPick],
    slots: &[usize],
    rate: impl Fn(&ArenaPick) -> Option<Counts>,
) -> Option<Vec<usize>> {
    let mut best: Option<Counts> = None;
    let mut tied = Vec::new();
    for &slot in slots {
        let n = rate(&picks[slot])?;
        match best
            .map(|b| n.compare_rate(b))
            .unwrap_or(std::cmp::Ordering::Greater)
        {
            std::cmp::Ordering::Greater => {
                best = Some(n);
                tied.clear();
                tied.push(slot);
            }
            std::cmp::Ordering::Equal => tied.push(slot),
            std::cmp::Ordering::Less => {}
        }
    }
    Some(tied)
}

// 全职业是唯一主排序键。只有并列第一的牌需要彼此比较职业样本。
fn recommend(picks: &mut [ArenaPick]) -> &'static str {
    if picks.len() != 3 {
        return "候选牌未齐，暂不排名";
    }
    let Some(top) = leaders(picks, &[0, 1, 2], |p| p.counts) else {
        return "全职业样本不全，暂不排名";
    };
    if top.len() == 1 {
        picks[top[0]].recommended = true;
        return "全职业选取率最高";
    }
    if let Some(tied) = leaders(picks, &top, |p| p.class_counts) {
        if tied.len() == 1 {
            picks[tied[0]].recommended = true;
            return "全职业并列，当前职业选取率最高";
        }
    }
    "全职业选取率并列，暂无唯一推荐"
}

impl ArenaPick {
    pub fn detail(&self) -> String {
        let rate = |v: Option<Counts>| v.map(Counts::detail).unwrap_or_else(|| "暂无样本".into());
        format!("全职业 {}\n本职业 {}", rate(self.counts), rate(self.class_counts))
    }
}

#[cfg(test)]
pub fn evaluate_arena_draft(snap: &GameSnapshot) -> AiAdvice {
    evaluate_with_stats(snap, &PickStats::default())
}

pub fn evaluate_with_stats(snap: &GameSnapshot, stats: &PickStats) -> AiAdvice {
    let draft = &snap.arena_draft;
    if draft.choosing_hero() {
        use crate::ai::picks::heroes::HeroRow;
        let best = draft.hero_rows.iter().find(|r| r.recommended);
        return AiAdvice {
            headline: best
                .map(|r| format!("推荐{} · 预估选取率最高", r.name))
                .unwrap_or_else(|| "竞技场 · 选择英雄".into()),
            summary: "按各职业选牌样本量估算选取率，胜率按实际对局统计。候选未齐时可查看右侧职业列表。"
                .into(),
            steps: draft
                .hero_rows
                .iter()
                .filter_map(|r| {
                    Some(format!(
                        "{} · {}　预估选取率 {}　胜率 {}",
                        ["左", "中", "右"][r.slot?],
                        r.name,
                        HeroRow::rate(r.estimated_pick),
                        HeroRow::rate(r.win_rate)
                    ))
                })
                .collect(),
            ..Default::default()
        };
    }
    let picked = &draft.picked_cards;
    let sample = |slot: usize, card: &Card| {
        let (counts, class_counts) = if draft.team_preview || snap.is_demo {
            (None, None)
        } else {
            stats.get(&draft.hero_class, card)
        };
        ArenaPick {
            slot,
            card: card.clone(),
            counts,
            class_counts,
            recommended: false,
        }
    };

    if draft.current_choices.is_empty() && draft.draft_mode != "DRAFTING" {
        return AiAdvice {
            headline: if picked.is_empty() {
                "竞技场 · 等待套牌日志".into()
            } else if draft.counts_pending() {
                format!(
                    "{}套牌 · 已识别 {} 种",
                    draft.hero_name,
                    snap.my_deck_remaining.len()
                )
            } else {
                format!("{}套牌 · 已同步 {} 张", draft.hero_name, picked.len())
            },
            summary: if draft.counts_pending() {
                "大厅日志可能省略重复牌，拿到同一套牌的开局代码后会自动补齐。"
            } else {
                "进入对局后，右侧将按实际抽牌更新剩余数量与概率。"
            }
            .into(),
            steps: Vec::new(),
            ..Default::default()
        };
    }

    if let Some(slots) = &draft.pending_slots {
        let picks: Vec<_> = slots
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.as_ref().map(|card| sample(i, card)))
            .collect();
        return AiAdvice {
            headline: format!("已识别 {} / 3 张 · 暂不排名", picks.len()),
            summary: "移开遮挡卡名和说明的提示，或在选牌面板补全卡名。".into(),
            arena_picks: picks,
            steps: Vec::new(),
            ..Default::default()
        };
    }
    if draft.current_choices.is_empty() {
        return AiAdvice {
            headline: format!(
                "竞技场选牌（{} · 已选 {} 张）",
                if draft.hero_name.is_empty() {
                    "未选职业"
                } else {
                    &draft.hero_name
                },
                picked.len()
            ),
            level: AdviceLevel::Info,
            summary: if draft.ocr_note.is_empty() {
                "保持炉石在前台，移开遮挡卡牌的提示。可按 Ctrl+Shift+S 重新识别。".to_string()
            } else {
                draft.ocr_note.clone()
            },
            steps: vec![
                "1. 在炉石竞技场 3 选 1 界面直接按 Ctrl+Shift+S，调用 Windows 原生中文 OCR 识别 3 张卡"
                    .to_string(),
                "2. 也可打开控制面板 -> 竞技场选牌工作台，手动输入 2 个字查找选取率".to_string(),
                "3. 选完 30 张后自动同步为记牌器基准牌库，进入竞技场实战直接开始记牌".to_string(),
            ],
            mulligan_tips: Vec::new(),
            arena_picks: Vec::new(),
            llm_status: String::new(),
            llm_analysis: String::new(),
        };
    }

    let mut picks: Vec<_> = draft
        .current_choices
        .iter()
        .enumerate()
        .map(|(i, c)| sample(i, c))
        .collect();
    let basis = if draft.team_preview {
        "团队选牌暂无整组样本"
    } else if snap.is_demo {
        "演示模式不参与排名"
    } else {
        recommend(&mut picks)
    };
    let best = picks.iter().find(|p| p.recommended);
    let headline = if let Some(p) = best {
        format!("推荐 {} · {}", p.card.name, basis)
    } else {
        basis.to_string()
    };
    let steps = picks
        .iter()
        .map(|p| {
            format!(
                "{} · {}　{}",
                p.slot + 1,
                p.card.name,
                p.detail().replace('\n', "　")
            )
        })
        .collect();
    AiAdvice {
        headline,
        summary: format!(
            "已选 {} 张 · 按全职业选取率推荐，并列时参考当前职业",
            picked.len()
        ),
        level: if best.is_some() {
            AdviceLevel::High
        } else {
            AdviceLevel::Info
        },
        steps,
        arena_picks: picks,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pick(a: u32, h: u32) -> ArenaPick {
        ArenaPick {
            card: Card::default(),
            slot: 0,
            counts: Some(Counts {
                picked: a,
                offered: 10000,
            }),
            class_counts: Some(Counts {
                picked: h,
                offered: 10000,
            }),
            recommended: false,
        }
    }
    fn winner(mut p: [ArenaPick; 3]) -> Option<usize> {
        recommend(&mut p);
        p.iter().position(|p| p.recommended)
    }
    #[test]
    fn global_wins_even_if_class_disagrees_or_display_rounds() {
        assert_eq!(
            winner([pick(1700, 1900), pick(1300, 1100), pick(2300, 2300)]),
            Some(2)
        );
        assert_eq!(
            winner([pick(2301, 1000), pick(2300, 9000), pick(2299, 9900)]),
            Some(0)
        );
    }
    #[test]
    fn only_tied_leaders_compare_class_rates() {
        let mut b = pick(2000, 3400);
        b.counts = Some(Counts {
            picked: 1,
            offered: 5,
        });
        assert_eq!(winner([pick(2000, 2000), b, pick(1999, 9000)]), Some(1));
        assert_eq!(
            winner([pick(2000, 2000), pick(2000, 2000), pick(1999, 9000)]),
            None
        );
    }
    #[test]
    fn missing_data_never_turns_into_a_score() {
        let mut b = pick(4000, 9000);
        b.class_counts = None;
        assert_eq!(winner([pick(2000, 2000), b.clone(), pick(1000, 1000)]), Some(1));
        assert_eq!(winner([pick(4000, 2000), b.clone(), pick(1000, 1000)]), None);
        b.counts = None;
        assert_eq!(winner([pick(4000, 2000), b, pick(1000, 1000)]), None);
    }
}
