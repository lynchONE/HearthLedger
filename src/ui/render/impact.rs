use super::*;
use crate::carddb::impact::{Impact, Zone, PAGE};

pub(super) fn draw(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    images: &mut TileRenderer<'_>,
    impact: &Impact,
    start: usize,
    x: f32,
    top: f32,
    w: f32,
    h: f32,
) {
    let gold = theme::c1();
    let cream = theme::rgb(theme::CARD_NAME_HEX, 1.0);
    let mint = rgba(0x48, 0xff, 0xe7, 1.0);
    let muted = theme::c2();
    let compact = w < 300.;
    let count = impact
        .groups
        .iter()
        .flat_map(|g| &g.hits)
        .map(|t| t.count)
        .sum::<i32>();
    draw_text_shadow(rt, &res.font_title, "关联卡牌", x, top + 6., w - 60., 29., gold);
    draw_text(
        rt,
        &res.font_right,
        &format!("{count} 张"),
        x,
        top + 6.,
        w,
        29.,
        cream,
    );
    theme::draw_line(rt, (x, top + 38.), (x + w, top + 38.), 1.0, theme::c3());
    let lines = impact.lines();
    let step = (h - 78.) / PAGE as f32;
    let mut index = 0;
    let mut line = || {
        let i = index;
        index += 1;
        (start..start + PAGE)
            .contains(&i)
            .then(|| top + 43. + (i - start) as f32 * step)
    };
    for group in &impact.groups {
        if let Some(y) = line() {
            let label = decks::shorten(&group.label, (w / 13.) as usize);
            draw_text(rt, &res.font_section, &label, x + 1., y, w - 2., step, gold);
        }
        if group.hits.is_empty() {
            if let Some(y) = line() {
                draw_text(
                    rt,
                    &res.font_body,
                    if impact.missing > 0 {
                        "暂无已知匹配牌"
                    } else {
                        "当前没有匹配的卡牌"
                    },
                    x + 8.,
                    y,
                    w - 12.,
                    step,
                    muted,
                );
            }
        }
        for t in &group.hits {
            let Some(y) = line() else {
                continue;
            };
            let (label, col) = match t.zone {
                Zone::Hand => ("手牌", mint),
                Zone::Deck => ("牌库", rgba(149, 205, 255, 1.)),
                Zone::Friend => ("我方", mint),
                Zone::Enemy => ("敌方", rgba(255, 162, 146, 1.)),
                Zone::Played => ("打出", rgba(222, 175, 255, 1.)),
            };
            let area = if t.position > 0 {
                format!("{label} {}", t.position)
            } else {
                label.into()
            };
            theme::fill_rect(rt, x, y + 1., w, step - 2., theme::c6());
            theme::fill_rect(rt, x, y + 1., 3., step - 2., col);
            draw_text(rt, &res.font_small, &area, x + 9., y, 53., step, col);
            let mut name_x = x + 60.;
            if !compact {
                // 使用卡面上半部的插画，下载完成前仍能直接阅读名字和位置。
                if let Some(bmp) = get_card_tile_bitmap(rt, images, &t.card_id) {
                    let size = unsafe { bmp.GetSize() };
                    let src = D2D_RECT_F {
                        left: size.width * 0.29,
                        right: size.width * 0.71,
                        top: size.height * 0.19,
                        bottom: size.height * 0.42,
                    };
                    let dst = D2D_RECT_F {
                        left: name_x,
                        top: y + 4.,
                        right: name_x + 36.,
                        bottom: y + step - 4.,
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
                }
                name_x += 44.;
            }
            let tail = if !t.stats.is_empty() {
                t.stats.clone()
            } else if t.count > 1 {
                format!("{} 费 ×{}", t.cost, t.count)
            } else {
                format!("{} 费", t.cost)
            };
            let space = x + w - name_x - 67.;
            draw_text(
                rt,
                &res.font_card,
                &decks::shorten(&t.name, (space / 14.) as usize),
                name_x,
                y,
                space,
                step,
                cream,
            );
            draw_text(rt, &res.font_right, &tail, x + w - 67., y, 58., step, col);
        }
    }
    let footer = match (lines > PAGE, impact.missing) {
        (true, n) if n > 0 => format!("Shift + 滚轮   {}/{} · 未识别 {n} 张", start + PAGE, lines),
        (true, _) => format!("Shift + 滚轮   {}–{} / {lines}", start + 1, start + PAGE),
        (_, n) if n > 0 => format!("牌库另有 {n} 张未识别"),
        _ => "按当前局面筛选 · 数字为从左到右的位置".into(),
    };
    theme::draw_line(rt, (x, top + h - 32.), (x + w, top + h - 32.), 1.0, theme::c3());
    draw_text(rt, &res.font_small, &footer, x, top + h - 30., w, 26., muted);
}
