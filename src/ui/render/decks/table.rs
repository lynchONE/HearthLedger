use super::*;

pub(super) fn height(s: &GameSnapshot) -> f32 {
    if s.in_match() && (s.table.options.timer || s.table.options.mana) {
        26.
    } else {
        0.
    }
}

pub(super) fn status(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) -> f32 {
    let h = height(s);
    if h == 0. {
        return y;
    }
    let opt = &s.table.options;
    let (available, capacity, locked) = if left {
        (s.opp_mana, s.opp_max_mana, s.table.opp_locked)
    } else {
        (s.my_mana, s.my_max_mana, s.table.my_locked)
    };
    let active = left != s.is_my_turn;
    let color = if active { rgba(129, 236, 195, 1.) } else { muted() };
    fill_round_rect(rt, 0., y, w, h - 1., 0., rgba(31, 30, 47, 1.));
    if active {
        fill_round_rect(rt, 0., y, 3., h - 1., 0., color);
    }
    if opt.mana {
        let width = if opt.timer { w - 111. } else { w - 12. };
        let label = format!("{available}/{capacity}");
        let tw = (label.len() as f32 * 8. + 9.).max(40.);
        draw_text(
            rt,
            &res.font_center_bold,
            &label,
            5.,
            y,
            tw,
            h,
            rgba(174, 216, 255, 1.),
        );
        let n = capacity.max(available).clamp(10, 20);
        let step = ((width - tw - 6.) / n as f32).min(15.);
        for i in 0..n {
            let c = if i < available {
                rgba(73, 166, 248, 1.)
            } else if i >= capacity - locked && i < capacity {
                rgba(248, 165, 83, 1.)
            } else if i < capacity {
                rgba(63, 84, 122, 1.)
            } else {
                rgba(55, 51, 67, 1.)
            };
            let x = tw + 9. + i as f32 * step;
            fill_round_rect(rt, x, y + 7., (step - 1.5).max(1.), 11., 1.5, c);
            if i < available {
                fill_round_rect(
                    rt,
                    x,
                    y + 7.,
                    (step - 1.5).max(1.),
                    2.,
                    1.,
                    rgba(178, 232, 255, 0.9),
                );
            }
        }
    }
    if opt.timer {
        let accent = if left {
            muted()
        } else if s.is_my_turn {
            rgba(139, 237, 196, 1.)
        } else {
            rgba(255, 171, 158, 1.)
        };
        draw_text(
            rt,
            &res.font_right,
            &s.clock_text(left),
            w - 106.,
            y,
            97.,
            h,
            accent,
        );
    }
    y + h
}

pub(super) fn board(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    mut y: f32,
    step: f32,
    visible: usize,
    slot: usize,
) -> f32 {
    let items = s.field(left);
    if items.is_empty() {
        return y;
    }
    let limit = if tiles.panel.folded[slot] {
        0
    } else {
        items.len().saturating_sub(visible)
    };
    let start = tiles.panel.start[slot].min(limit);
    tiles.panel.start[slot] = start;
    let hint = if limit > 0 {
        format!("{}–{} / {} ↕", start + 1, start + visible, items.len())
    } else if s.table.options.order {
        "数字为入场序".into()
    } else {
        "从左到右".into()
    };
    bar(
        rt,
        res,
        tiles.panel,
        slot,
        y,
        w,
        "战场与效果",
        items.len() as i32,
        &hint,
        rgba(144, 217, 241, 1.),
        step * visible as f32,
        limit,
    );
    y += BAR;
    for r in items.iter().skip(start).take(visible) {
        let h = step - 1.;
        let tag = if r.sequence > 0 && s.table.options.order {
            format!("#{}", r.sequence)
        } else {
            r.kind.to_string()
        };
        let tw = if r.stat.is_empty() {
            0.
        } else {
            (r.stat.chars().count() as f32 * 8. + 10.).max(43.)
        };
        let ink = if matches!(r.kind, "效果" | "附加") {
            rgba(77, 48, 84, 1.)
        } else {
            rgba(37, 58, 78, 1.)
        };
        fill_round_rect(rt, PAD, y, 38., h, 2., ink);
        draw_text(rt, &res.font_center_bold, &tag, PAD, y, 38., h, cream());
        if r.kind == "附加" {
            let width = w - 2. * PAD - 39. - tw;
            fill_round_rect(rt, PAD + 39., y, width, h, 2., rgba(49, 38, 60, 1.));
            draw_text(
                rt,
                &res.font_card,
                &shorten(&r.card.name, ((width - 14.) / 15.) as usize),
                PAD + 46.,
                y,
                width - 14.,
                h,
                cream(),
            );
            tiles.hits.push(CardHit {
                id: r.hover_id(left),
                rect: D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: w - PAD,
                    bottom: y + h,
                },
            });
        } else {
            row(
                rt,
                res,
                tiles,
                PAD + 39.,
                y,
                w - 2. * PAD - 39. - tw,
                h,
                &r.card,
                false,
            );
        }
        if tw > 0. {
            fill_round_rect(rt, w - PAD - tw, y, tw, h, 1., ink);
            draw_text(
                rt,
                &res.font_center_bold,
                &r.stat,
                w - PAD - tw,
                y,
                tw,
                h,
                if r.status.contains("冻结") {
                    rgba(122, 219, 255, 1.)
                } else {
                    gold()
                },
            );
        }
        if let Some(hit) = tiles.hits.last_mut() {
            hit.rect.left = PAD;
            hit.rect.right = w - PAD;
            hit.id = r.hover_id(left);
        }
        y += step;
    }
    y
}
