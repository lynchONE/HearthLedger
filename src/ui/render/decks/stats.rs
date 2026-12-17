use super::*;
use crate::counters::Counters;

fn counters(s: &GameSnapshot, left: bool) -> &Counters {
    if left {
        &s.opp_stats
    } else {
        &s.my_stats
    }
}
pub(super) fn height(s: &GameSnapshot, left: bool) -> f32 {
    if s.mode == GameMode::ArenaDraft {
        0.
    } else if s.in_match() && s.table.options.mechanics && !counters(s, left).progress.lines.is_empty() {
        73.
    } else {
        49.
    }
}

// 宽度仅 14 DIP，直接画图形避免系统符号字体不全。
fn icon(rt: &ID2D1RenderTarget, i: usize, x: f32, y: f32, c: D2D1_COLOR_F) {
    let stroke = |a: f32, b: f32, p: f32, q: f32| line(rt, (x + a, y + b), (x + p, y + q), 1.5, c);
    match i {
        0 => {
            for d in [-1., 1.] {
                stroke(-6. * d, 6., 5.5 * d, -5.5);
                stroke(-5.7 * d, 1.5, -1.5 * d, 5.7);
                stroke(3. * d, -5.5, 5.5 * d, -5.5);
                stroke(5.5 * d, -5.5, 5.5 * d, -3.);
            }
        }
        1 => {
            for d in [-1., 1.] {
                stroke(0., -4., 6. * d, -6.);
                stroke(6. * d, -6., 6. * d, 4.);
                stroke(6. * d, 4., 0., 6.);
                stroke(0., -4., 0., 6.);
            }
        }
        2 => {
            fill_round_rect(rt, x - 6., y - 6., 12., 10., 5., c);
            fill_round_rect(rt, x - 3.5, y + 1., 7., 5., 1., c);
            for d in [-1., 1.] {
                fill_round_rect(
                    rt,
                    x + 2.55 * d - 1.45,
                    y - 2.5,
                    2.9,
                    3.,
                    1.4,
                    rgba(27, 20, 31, 1.),
                );
            }
        }
        3 => {
            for (j, v) in [5., 11., 8.].into_iter().enumerate() {
                fill_round_rect(rt, x - 6. + j as f32 * 4.5, y + 5. - v, 3., v, 1., c);
            }
        }
        4 => {
            for d in [-1., 1.] {
                stroke(-7., 0., 0., 4.8 * d);
                stroke(0., 4.8 * d, 7., 0.);
            }
            fill_round_rect(rt, x - 2.2, y - 2.2, 4.4, 4.4, 2., c);
        }
        7 => {
            for d in [-1., 1.] {
                stroke(0., -7., 6. * d, -4.);
                stroke(6. * d, -4., 5. * d, 2.);
                stroke(5. * d, 2., 0., 7.);
            }
            stroke(0., -3., 0., 3.);
            stroke(-3., 0., 3., 0.);
        }
        6 => {
            stroke(-5., 6., 5., -5.);
            stroke(-4., -6., 2., -6.);
            stroke(2., -6., 6., -2.);
            stroke(6., -2., 6., 4.);
        }
        8 => {
            stroke(-4., 0., 2., -7.);
            stroke(-4., 0., 4., 0.);
            stroke(4., 0., -2., 7.);
        }
        9 => {
            stroke(-5., -4., -1., -4.);
            stroke(-1., -4., -1., 0.);
            stroke(-1., 0., -5., 0.);
            stroke(-5., 0., -5., 6.);
            stroke(2., -4., 6., 6.);
        }
        _ => {
            for d in [-1., 1.] {
                stroke(0., -7., d * 5., 0.);
                stroke(d * 5., 0., 0., 7.);
                stroke(0., -6., 0., 6.);
            }
        }
    }
}
pub(super) fn ribbon(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    t: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) {
    let c = counters(s, left);
    let side = if left { "left" } else { "right" };
    let blue = rgba(115, 204, 255, 1.);
    let purple = rgba(211, 156, 255, 1.);
    let rose = rgba(251, 145, 151, 1.);
    let mint = rgba(124, 224, 190, 1.);
    if height(s, left) > 49. {
        let top = y + 49.;
        let p = &c.progress;
        fill_round_rect(rt, 0., top, w, 23., 0., rgba(43, 35, 54, 1.));
        if !p.rune_label.is_empty() {
            draw_text(rt, &res.font_small, "符文", 10., top, 32., 23., muted());
            let label = if p.rune_label.chars().count() > 4 {
                "见详情"
            } else {
                p.rune_label.as_str()
            };
            for (i, key) in label.chars().enumerate() {
                let x = 42. + i as f32 * 19.;
                let accent = match key {
                    '血' => rose,
                    '冰' => blue,
                    '邪' => mint,
                    _ => muted(),
                };
                draw_text(
                    rt,
                    &res.font_center_bold,
                    &key.to_string(),
                    x,
                    top,
                    19.,
                    23.,
                    accent,
                );
            }
            draw_text(
                rt,
                &res.font_right,
                &format!("尸体 {} · 已用 {}", c.corpses, p.corpses_spent),
                120.,
                top,
                w - 130.,
                23.,
                mint,
            );
        } else {
            let lines = &p.lines;
            draw_text(rt, &res.font_small, &lines[0], 10., top, w - 76., 23., cream());
            let note = if lines.len() > 1 {
                format!("+{} 项", lines.len() - 1)
            } else {
                "详情".into()
            };
            draw_text(rt, &res.font_right, &note, w - 70., top, 60., 23., purple);
        }
        t.hits.push(CardHit {
            id: format!("counter:{side}:12"),
            rect: D2D_RECT_F {
                left: 0.,
                right: w,
                top,
                bottom: top + 23.,
            },
        });
    }
    let mut items = vec![
        (0, c.attack.to_string(), gold(), ""),
        (1, c.schools.len().to_string(), blue, ""),
        (2, c.dead.to_string(), purple, ""),
        (3, c.cards_turn.to_string(), mint, ""),
        (7, c.powers.to_string(), rose, ""),
    ];
    if c.plagues_shuffled > 0 {
        items.push((11, c.plagues_shuffled.to_string(), mint, "TTN_850"));
    }
    if c.cult || c.eye > 0 || c.abilities != 0 {
        items.push((
            4,
            if c.abilities != 0 {
                format!("{}/4", c.abilities.count_ones())
            } else {
                (c.cthun + c.eye).to_string()
            },
            purple,
            if c.eye > 0 || c.abilities != 0 {
                "BE_013"
            } else {
                "OG_280"
            },
        ));
    }
    if c.shattered {
        items.push((5, format!("{}/4", c.fragments.count_ones()), purple, "DMF_254"));
    }
    if c.excavate > 0 {
        items.push((6, c.excavate.to_string(), gold(), "WW_001"));
    }
    if (if left { &s.opp_class } else { &s.my_class }) == "DEATHKNIGHT" {
        items.push((10, c.corpses.to_string(), mint, "RLK_503"));
    }
    if c.overload > 0 {
        items.push((8, c.overload.to_string(), blue, ""));
    }
    if c.fatigue > 0 {
        items.push((9, c.fatigue.to_string(), rose, ""));
    }
    let max_items = ((w - 6.) / 35.).floor() as usize;
    if items.len() > max_items {
        items.remove(4);
    }
    items.truncate(max_items.max(1));
    let pitch = ((w - 6.) / items.len() as f32).min(52.);
    let margin = (w - pitch * items.len() as f32) / 2.;
    for (j, (idx, value, accent, art)) in items.into_iter().enumerate() {
        let x = margin + pitch * (j as f32 + 0.5);
        let cy = y + 28.;
        t.hits.push(CardHit {
            id: format!("counter:{side}:{idx}"),
            rect: D2D_RECT_F {
                left: x - 17.,
                right: x + 17.,
                top: y + 2.,
                bottom: y + 45.,
            },
        });
        let dark = rgba(19, 16, 26, 1.);
        fill_grad_round_rect(
            rt,
            x - 14.,
            cy - 14.,
            28.,
            28.,
            14.,
            D2D1_COLOR_F { a: 0.42, ..accent },
            rgba(27, 20, 37, 1.),
            false,
        );
        if let Some(bmp) = get_card_tile_bitmap(rt, t, art) {
            let size = unsafe { bmp.GetSize() };
            let d = size.width.min(size.height) * 0.5;
            let src = D2D_RECT_F {
                left: size.width * 0.5 - d,
                top: size.height * 0.5 - d,
                right: size.width * 0.5 + d,
                bottom: size.height * 0.5 + d,
            };
            let dst = D2D_RECT_F {
                left: x - 13.5,
                right: x + 13.5,
                top: cy - 13.5,
                bottom: cy + 13.5,
            };
            unsafe {
                rt.DrawBitmap(
                    bmp,
                    Some(&dst),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    Some(&src),
                );
            }
            stroke_round_rect(rt, x - 16.5, cy - 16.5, 33., 33., 16.5, 7., dark);
        } else {
            icon(rt, idx, x, cy + 1., accent);
        }
        stroke_round_rect(rt, x - 14., cy - 14., 28., 28., 14., 1.45, accent);
        let badge = (value.len() as f32 * 8. + 7.).max(19.);
        fill_round_rect(rt, x - badge / 2. - 1., y + 2., badge + 2., 17., 6., dark);
        fill_round_rect(rt, x - badge / 2., y + 3., badge, 15., 5., accent);
        draw_text(
            rt,
            &res.font_center_bold,
            &value,
            x - badge / 2.,
            y + 2.,
            badge,
            16.,
            dark,
        );
    }
}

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
            lines.push(format!(
                "当前在库  {}    已触发  {}",
                target.plagues, target.plagues_cast
            ));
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
                board
                    .iter()
                    .filter(|e| e.card_type == "MINION" && !e.dormant)
                    .count(),
                board.iter().filter(|e| e.taunt && !e.dormant).count()
            ));
            lines.push("按场上随从攻击力相加，含已攻击".into());
            lines.push("和冻结随从，不等于本回合伤害。".into());
            "场攻"
        }
        1 => {
            lines.push(format!(
                "法术 {} 张     已见 {} 种派系",
                c.spells,
                c.schools.len()
            ));
            for name in ["奥术", "火焰", "冰霜", "自然", "神圣", "暗影", "邪能"] {
                lines.push(format!(
                    "{name}     {}",
                    c.schools.get(name).copied().unwrap_or(0)
                ));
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
            lines.push(format!(
                "已见抽牌  {}    累计治疗  {}",
                c.progress.drawn, c.progress.healed
            ));
            lines.push(format!(
                "累计过载  {}    消耗尸体  {}",
                c.progress.overload_total, c.progress.corpses_spent
            ));
            lines.push(format!("累计消耗法力  {}    过载  {}", c.spent, c.overload));
            lines.push(format!(
                "英雄技能  {} 次    技能伤害  {}",
                c.powers, c.power_damage
            ));
            lines.push(format!("累计获得护甲  {}    疲劳  {}", c.armor, c.fatigue));
            lines.push(format!(
                "武器  {}    地标  {}    奥秘  {}",
                c.weapons, c.locations, c.secrets
            ));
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
                            format!(
                                "之{name}  {}",
                                if c.fragments & (1 << i) != 0 {
                                    "已出"
                                } else {
                                    "未见"
                                }
                            )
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
        rt.Clear(Some(&rgba(27, 22, 34, 1.)));
    }
    stroke_round_rect(rt, 1., 1., w - 2., h - 2., 6., 1., rgba(154, 121, 91, 1.));
    draw_text(
        rt,
        &res.font_title,
        &format!("{side} · {title}"),
        14.,
        4.,
        w - 28.,
        31.,
        gold(),
    );
    draw_gold_divider(rt, 10., 36., w - 10.);
    for (idx, text) in lines.iter().enumerate() {
        draw_text(
            rt,
            &res.font_small,
            text,
            14.,
            43. + idx as f32 * 23.,
            w - 24.,
            23.,
            cream(),
        );
    }
    unsafe { rt.EndDraw(None, None) }
}
