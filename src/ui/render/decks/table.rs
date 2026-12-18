//! 可选内置法力水晶条（默认关闭，对齐 Firestone 默认无内置法力条；开启时采用 Firestone 深蓝冰蓝样式）。
use super::*;

pub(super) fn height(s: &GameSnapshot) -> f32 {
    if s.in_match() && s.table.options.mana {
        24.0
    } else {
        0.0
    }
}

pub(super) fn mana_bar(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) -> f32 {
    let h = height(s);
    if h == 0.0 {
        return y;
    }
    let (available, capacity, locked) = if left {
        (s.opp_mana, s.opp_max_mana, s.table.opp_locked)
    } else {
        (s.my_mana, s.my_max_mana, s.table.my_locked)
    };
    fill_rect(rt, 0.0, y, w, h, c7());
    stroke_rect(rt, 0.0, y, w, h, 1.0, c4());
    let label = format!("{available}/{capacity}");
    let tw = 38.0;
    draw_text(rt, &res.font_tiny_center, &label, 4.0, y, tw, h, c1());
    let n = capacity.max(available).clamp(10, 20);
    let area = (w - tw - 12.0).max(20.0);
    let step = (area / n as f32).min(14.0);
    let cw = (step - 1.5).max(1.5);
    for i in 0..n {
        let col = if i < available {
            rgba(0x35, 0x7e, 0xe3, 1.0)
        } else if i >= capacity - locked && i < capacity {
            gold()
        } else if i < capacity {
            c4()
        } else {
            c5()
        };
        let x = tw + 6.0 + i as f32 * step;
        fill_rect(rt, x, y + 6.5, cw, 11.0, col);
        if i < available {
            fill_rect(rt, x, y + 6.5, cw, 2.0, c1());
        }
    }
    y + h
}
