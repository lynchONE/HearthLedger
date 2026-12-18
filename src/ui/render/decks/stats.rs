//! Firestone 计数器数据描述符、矢量图标与冰蓝主题悬停详情浮窗。
use super::*;
use crate::counters::Counters;

#[derive(Clone, Debug)]
pub struct CounterBadge {
    pub slot: usize,
    pub value: String,
    pub border: D2D1_COLOR_F,
    pub art_id: &'static str,
    /// `true` 表示场攻样式（Firestone `attack-counter`：圆内数字 + 顶部图标）
    pub is_attack: bool,
}

fn counters(s: &GameSnapshot, left: bool) -> &Counters {
    if left {
        &s.opp_stats
    } else {
        &s.my_stats
    }
}

/// 生成单侧当前活跃的 Firestone 独立圆形计数器列表（仅显示相关/非零项，避免画面杂乱）
pub fn collect_counters(s: &GameSnapshot, left: bool) -> Vec<CounterBadge> {
    if !s.in_match() {
        return vec![];
    }
    let opt = &s.table.options;
    let c = counters(s, left);
    let mut items = Vec::new();
    let show_atk = if left {
        opt.show_opp_attack_counter
    } else {
        opt.show_attack_counter
    };
    if show_atk && (c.attack > 0 || s.is_demo) && !opt.disabled_counters.contains(&0) {
        items.push(CounterBadge {
            slot: 0,
            value: c.attack.to_string(),
            border: c1(),
            art_id: "",
            is_attack: true,
        });
    }
    if !opt.show_counters || !opt.mechanics {
        return items;
    }
    let blue = rgba(0x5b, 0xb5, 0xff, 1.0);
    let purple = rgba(0xc4, 0x8a, 0xff, 1.0);
    let rose = rgba(0xff, 0x7b, 0x89, 1.0);
    let mint = rgba(0x61, 0xd8, 0xa8, 1.0);

    if (if left { &s.opp_class } else { &s.my_class }) == "DEATHKNIGHT" {
        items.push(CounterBadge {
            slot: 10,
            value: c.corpses.to_string(),
            border: mint,
            art_id: "RLK_503",
            is_attack: false,
        });
    }
    if c.plagues_shuffled > 0 {
        items.push(CounterBadge {
            slot: 11,
            value: c.plagues_shuffled.to_string(),
            border: mint,
            art_id: "TTN_850",
            is_attack: false,
        });
    }
    if c.cult || c.eye > 0 || c.abilities != 0 {
        items.push(CounterBadge {
            slot: 4,
            value: if c.abilities != 0 {
                format!("{}/4", c.abilities.count_ones())
            } else if let Some((a, b)) = c.cult_stats {
                format!("{a}/{b}")
            } else {
                (c.cthun + c.eye).to_string()
            },
            border: purple,
            art_id: if c.eye > 0 || c.abilities != 0 { "BE_013" } else { "OG_280" },
            is_attack: false,
        });
    }
    if c.shattered {
        items.push(CounterBadge {
            slot: 5,
            value: format!("{}/4", c.fragments.count_ones()),
            border: purple,
            art_id: "DMF_254",
            is_attack: false,
        });
    }
    if c.excavate > 0 {
        items.push(CounterBadge {
            slot: 6,
            value: c.excavate.to_string(),
            border: gold(),
            art_id: "WW_001",
            is_attack: false,
        });
    }
    if !c.schools.is_empty() {
        items.push(CounterBadge {
            slot: 1,
            value: c.schools.len().to_string(),
            border: blue,
            art_id: "",
            is_attack: false,
        });
    }
    if c.dead > 0 {
        items.push(CounterBadge {
            slot: 2,
            value: c.dead.to_string(),
            border: purple,
            art_id: "",
            is_attack: false,
        });
    }
    if c.cards_turn > 0 {
        items.push(CounterBadge {
            slot: 3,
            value: c.cards_turn.to_string(),
            border: c1(),
            art_id: "",
            is_attack: false,
        });
    }
    if c.overload > 0 {
        items.push(CounterBadge {
            slot: 8,
            value: c.overload.to_string(),
            border: blue,
            art_id: "",
            is_attack: false,
        });
    }
    if c.fatigue > 0 {
        items.push(CounterBadge {
            slot: 9,
            value: c.fatigue.to_string(),
            border: rose,
            art_id: "",
            is_attack: false,
        });
    }
    if !c.progress.lines.is_empty() && c.progress.rune_label.is_empty() {
        items.push(CounterBadge {
            slot: 12,
            value: c.progress.lines.len().to_string(),
            border: gold(),
            art_id: "",
            is_attack: false,
        });
    }
    let teal = rgba(0x48, 0xe8, 0xd8, 1.0);
    if c.progress.elemental_streak > 0 {
        items.push(CounterBadge {
            slot: 13,
            value: c.progress.elemental_streak.to_string(),
            border: gold(),
            art_id: "UNG_813",
            is_attack: false,
        });
    }
    if c.progress.combo_played > 0 {
        items.push(CounterBadge {
            slot: 14,
            value: c.progress.combo_played.to_string(),
            border: purple,
            art_id: "EX1_129",
            is_attack: false,
        });
    }
    if c.progress.other_class_played > 0 {
        items.push(CounterBadge {
            slot: 15,
            value: c.progress.other_class_played.to_string(),
            border: teal,
            art_id: "LOE_012",
            is_attack: false,
        });
    }
    if c.progress.has_ceaseless_expanse {
        items.push(CounterBadge {
            slot: 16,
            value: (100 - c.progress.ceaseless_count).max(0).to_string(),
            border: gold(),
            art_id: "GDB_142",
            is_attack: false,
        });
    }
    if c.progress.damage_taken_on_turn > 0 {
        items.push(CounterBadge {
            slot: 17,
            value: c.progress.damage_taken_on_turn.to_string(),
            border: rose,
            art_id: "SW_091",
            is_attack: false,
        });
    }
    if c.progress.locations_used > 0 {
        items.push(CounterBadge {
            slot: 18,
            value: c.progress.locations_used.to_string(),
            border: c1(),
            art_id: "REV_018",
            is_attack: false,
        });
    }
    if c.progress.corpses_spent > 0 && (if left { &s.opp_class } else { &s.my_class }) == "DEATHKNIGHT" {
        items.push(CounterBadge {
            slot: 19,
            value: c.progress.corpses_spent.to_string(),
            border: mint,
            art_id: "RLK_741",
            is_attack: false,
        });
    }
    if !opt.disabled_counters.is_empty() {
        items.retain(|it| !opt.disabled_counters.contains(&it.slot));
    }
    items.truncate(10);
    items
}

/// 计数器矢量图标（供独立圆形徽章在无卡图时绘制）
pub fn draw_counter_icon(rt: &ID2D1RenderTarget, slot: usize, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) {
    let k = r / 8.0;
    let stroke = |a: f32, b: f32, p: f32, q: f32| {
        draw_line(rt, (x + a * k, y + b * k), (x + p * k, y + q * k), (1.45 * k).max(1.1), c);
    };
    match slot {
        0 => {
            // 交叉剑（场攻）
            for d in [-1.0, 1.0] {
                stroke(-5.5 * d, 5.5, 5.2 * d, -5.2);
                stroke(-5.2 * d, 1.4, -1.4 * d, 5.2);
            }
        }
        1 => {
            // 法术书
            for d in [-1.0, 1.0] {
                stroke(0.0, -3.8, 5.8 * d, -5.6);
                stroke(5.8 * d, -5.6, 5.8 * d, 3.8);
                stroke(5.8 * d, 3.8, 0.0, 5.6);
                stroke(0.0, -3.8, 0.0, 5.6);
            }
        }
        2 => {
            // 骷髅（阵亡随从）
            fill_round_rect(rt, x - 5.5 * k, y - 5.5 * k, 11.0 * k, 9.2 * k, 4.6 * k, c);
            fill_round_rect(rt, x - 3.2 * k, y + 1.0 * k, 6.4 * k, 4.6 * k, 1.0 * k, c);
            for d in [-1.0, 1.0] {
                fill_circle(rt, x + 2.3 * d * k, y - 1.2 * k, 1.35 * k, c7());
            }
        }
        3 => {
            // 本回合出牌（扇形卡牌）
            for (j, v) in [4.5, 10.0, 7.2].into_iter().enumerate() {
                fill_rect(rt, x + (-5.6 + j as f32 * 4.2) * k, y + (4.8 - v) * k, 2.8 * k, v * k, c);
            }
        }
        4 => {
            // 克苏恩之眼
            for d in [-1.0, 1.0] {
                stroke(-6.5, 0.0, 0.0, 4.4 * d);
                stroke(0.0, 4.4 * d, 6.5, 0.0);
            }
            fill_circle(rt, x, y, 2.1 * k, c);
        }
        6 => {
            // 发掘镐
            stroke(-4.8, 5.4, 4.6, -4.6);
            stroke(-3.8, -5.5, 2.0, -5.5);
            stroke(2.0, -5.5, 5.5, -2.0);
            stroke(5.5, -2.0, 5.5, 3.8);
        }
        8 => {
            // 过载闪电
            stroke(-3.6, 0.0, 1.8, -6.2);
            stroke(-3.6, 0.0, 3.6, 0.0);
            stroke(3.6, 0.0, -1.8, 6.2);
        }
        9 => {
            // 疲劳
            stroke(-4.5, -3.5, -1.0, -3.5);
            stroke(-1.0, -3.5, -1.0, 0.0);
            stroke(-1.0, 0.0, -4.5, 0.0);
            stroke(-4.5, 0.0, -4.5, 5.2);
            stroke(1.8, -3.5, 5.4, 5.2);
        }
        12..=19 => {
            // 机制星芒
            stroke(0.0, -6.0, 0.0, 6.0);
            stroke(-6.0, 0.0, 6.0, 0.0);
            stroke(-3.8, -3.8, 3.8, 3.8);
            stroke(-3.8, 3.8, 3.8, -3.8);
        }
        _ => {
            // 菱形/符文
            for d in [-1.0, 1.0] {
                stroke(0.0, -6.2, d * 4.5, 0.0);
                stroke(d * 4.5, 0.0, 0.0, 6.2);
            }
            stroke(0.0, -5.2, 0.0, 5.2);
        }
    }
}

/// 计数器悬停详情浮窗（Firestone 深蓝冰蓝主题）
pub fn counter_detail(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    left: bool,
    slot: usize,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    let c = counters(s, left);
    let board = if left { &s.opp_board } else { &s.my_board };
    let side = if left { "对手" } else { "我方" };
    let mut lines = vec![];
    let title = match slot {
        13..=19 => {
            match slot {
                13 => {
                    lines.push(format!("连续打出元素  {} 回合", c.progress.elemental_streak));
                    lines.push(format!("本局累计打出元素  {} 张", c.progress.elementals));
                    "元素连击"
                }
                14 => {
                    lines.push(format!("本局打出连击牌  {} 张", c.progress.combo_played));
                    "连击牌计数"
                }
                15 => {
                    lines.push(format!("本局打出他职业牌  {} 张", c.progress.other_class_played));
                    lines.push("不含中立牌与当前英雄同职业牌".into());
                    "他职业牌"
                }
                16 => {
                    lines.push(format!("已累计抽牌/出牌/阵亡  {}", c.progress.ceaseless_count));
                    lines.push(format!("估算无界空宇当前费用  {}", (100 - c.progress.ceaseless_count).max(0)));
                    "无界空宇"
                }
                17 => {
                    lines.push(format!("己方回合累计掉血  {}", c.progress.damage_taken_on_turn));
                    "回合自残"
                }
                18 => {
                    lines.push(format!("本局使用地标次数  {}", c.progress.locations_used));
                    lines.push(format!("本局打出地标牌  {} 张", c.locations));
                    "地标使用"
                }
                _ => {
                    lines.push(format!("累计消耗尸体  {}", c.progress.corpses_spent));
                    lines.push(format!("当前剩余尸体  {}", c.corpses));
                    "消耗尸体"
                }
            }
        }
        12 => {
            lines.clone_from(&c.progress.lines);
            if !c.progress.rune_label.is_empty() {
                lines.push(if s.mode == GameMode::ArenaMatch {
                    "竞技场仅列已见符文要求".into()
                } else if left && s.opponent.specified {
                    "按指定套牌和已见原牌推断".into()
                } else {
                    "按原牌各色最高需求推断".into()
                });
            }
            lines.push("打出、召唤与阵亡分别计数".into());
            lines.push("仅统计观察到的公开事件".into());
            "局内机制"
        }
        11 => {
            let target = s.inserts(!left);
            let count = |id: &str| {
                target
                    .active
                    .iter()
                    .filter(|r| r.card.card_id == id)
                    .map(|r| r.card.total)
                    .sum::<i32>()
            };
            lines.push(format!("累计洗入敌方牌库  {}", c.plagues_shuffled));
            lines.push(format!("当前在库  {}    已触发  {}", target.plagues, target.plagues_cast));
            lines.push(format!(
                "鲜血  {}    邪恶  {}    冰霜  {}",
                count("TTN_450t"),
                count("TTN_450t2"),
                count("TTN_450t3")
            ));
            if target.endless {
                lines.push("海拉生效，疫病不会终结".into());
            }
            lines.push("类型未公开时只计入总数。".into());
            "疫病"
        }
        0 => {
            let hero = if left { s.opp_hero_atk } else { s.my_hero_atk };
            lines.push(format!("随从场攻  {}      英雄攻击  {}", c.attack, hero));
            lines.push(format!(
                "场上随从  {}      嘲讽  {}",
                board.iter().filter(|e| e.card_type == "MINION" && !e.dormant).count(),
                board.iter().filter(|e| e.taunt && !e.dormant).count()
            ));
            lines.push("按场上随从攻击力相加，含已攻击".into());
            lines.push("和冻结随从，不等于本回合伤害。".into());
            "场攻"
        }
        1 => {
            lines.push(format!("法术 {} 张     已见 {} 种派系", c.spells, c.schools.len()));
            for name in ["奥术", "火焰", "冰霜", "自然", "神圣", "暗影", "邪能"] {
                lines.push(format!("{name}     {}", c.schools.get(name).copied().unwrap_or(0)));
            }
            lines.push("只计已公开的打出记录，无派系不计种类".into());
            "法术派系"
        }
        2 => {
            lines.push(format!("本局阵亡  {}    本回合  {}", c.dead, c.died_turn));
            lines.push(format!("本回合消灭随从  {}", c.killed_turn));
            lines.push(format!(
                "打出随从  {}    战吼  {}    亡语  {}",
                c.minions, c.battlecry, c.deathrattle
            ));
            let races = c
                .tribes
                .iter()
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>();
            lines.push(format!("已打出随从种族  {} 种", races.len()));
            for row in races.chunks(4) {
                lines.push(row.join("   "));
            }
            "随从统计"
        }
        7 => {
            lines.push(format!("使用英雄技能  {} 次", c.powers));
            lines.push(format!("英雄技能累计伤害  {}", c.power_damage));
            lines.push(format!("本局累计获得护甲  {}", c.armor));
            "英雄技能"
        }
        3 | 6 | 8 | 9 | 10 => {
            lines.push(format!("本回合抽牌  {}    出牌  {}", c.drew_turn, c.cards_turn));
            lines.push(format!("已见抽牌  {}    累计治疗  {}", c.progress.drawn, c.progress.healed));
            lines.push(format!(
                "累计过载  {}    消耗尸体  {}",
                c.progress.overload_total, c.progress.corpses_spent
            ));
            lines.push(format!("累计消耗法力  {}    过载  {}", c.spent, c.overload));
            lines.push(format!("英雄技能  {} 次    技能伤害  {}", c.powers, c.power_damage));
            lines.push(format!("累计获得护甲  {}    疲劳  {}", c.armor, c.fatigue));
            lines.push(format!("武器  {}    地标  {}    奥秘  {}", c.weapons, c.locations, c.secrets));
            lines.push(format!("打出衍生牌  {}     尸体  {}", c.generated, c.corpses));
            lines.push(format!("发掘阶级  {}", c.excavate));
            if slot == 3 {
                lines.push(format!("克苏恩  {} 次    帝国之眼  {} 次", c.cthun, c.eye));
                lines.push(format!(
                    "破碎之劫  {} 次    碎片  {}/4",
                    c.broken,
                    c.fragments.count_ones()
                ));
                lines.push(if c.plagues_shuffled > 0 {
                    format!("累计洗入对方牌库的疫病  {}", c.plagues_shuffled)
                } else {
                    "基于本局公开记录".into()
                });
            }
            match slot {
                6 => "发掘阶级",
                8 => "过载",
                9 => "疲劳",
                10 => "尸体",
                _ => "本回合出牌与对局统计",
            }
        }
        _ => {
            lines.push(format!("经典克苏恩  {} 次    帝国之眼  {} 次", c.cthun, c.eye));
            lines.push(
                c.cult_stats
                    .map(|(a, b)| format!("身材 {a}/{b}    增益 {:+}/{:+}", a - 6, b - 6))
                    .unwrap_or_else(|| "经典克苏恩增益尚未公开".into()),
            );
            lines.push(format!(
                "破碎之劫  {} 次     碎片  {}/4",
                c.broken,
                c.fragments.count_ones()
            ));
            for pair in 0..2 {
                lines.push(
                    ["眼", "心", "躯", "口"]
                        .iter()
                        .enumerate()
                        .skip(pair * 2)
                        .take(2)
                        .map(|(i, name)| {
                            format!("之{name}  {}", if c.fragments & (1 << i) != 0 { "已出" } else { "未见" })
                        })
                        .collect::<Vec<_>>()
                        .join("        "),
                );
            }
            if c.abilities != 0 {
                let seen = ["愤怒", "领域", "凝视", "仆从"]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| (c.abilities & (1 << i) != 0).then_some(*v))
                    .collect::<Vec<_>>();
                lines.push(format!("技能 {}/4  {}", seen.len(), seen.join(" · ")));
            }
            "克苏恩"
        }
    };
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    fill_rect(rt, 0.0, 0.0, w, h, c7());
    stroke_rect(rt, 0.0, 0.0, w, h, 1.0, c1());
    fill_rect(rt, 1.0, 1.0, w - 2.0, 32.0, c6());
    draw_line(rt, (1.0, 33.0), (w - 1.0, 33.0), 1.0, c3());
    draw_text(rt, &res.font_title_fs, &format!("{side} · {title}"), 12.0, 1.0, w - 24.0, 32.0, c1());
    let mut y = 40.0;
    for text in lines {
        if y + 18.0 > h - 6.0 {
            break;
        }
        draw_text(rt, &res.font_small, &text, 12.0, y, w - 24.0, 20.0, rgb(CARD_NAME_HEX, 0.96));
        y += 20.5;
    }
    unsafe { rt.EndDraw(None, None) }
}
