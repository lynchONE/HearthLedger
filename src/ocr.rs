use crate::ai::llm;
use crate::carddb::{class_cn, Card, CardDb};
use crate::config::LlmConfig;
use crate::ui::tracker::{find_hearthstone_window, WindowRect};

/// 一次竞技场 3 选 1 识卡结果
#[derive(Debug, Clone)]
pub struct ArenaOcrResult {
    pub cards: Vec<Card>,
    pub raw_texts: Vec<String>,
    pub summary_note: String,
    pub vision_comment: String,
}

/// 合规被动识别当前炉石窗口中的竞技场 3 选 1 候选卡
/// 严格不读取游戏进程内存、不注入任何代码、不发送任何输入，仅被动截取画面候选区并调用系统离线 OCR（或可选视觉模型）
pub fn recognize_arena_choices(
    db: &CardDb,
    llm_cfg: &LlmConfig,
    hero_class: &str,
) -> Result<ArenaOcrResult, String> {
    let hs = find_hearthstone_window().ok_or_else(|| {
        "未检测到运行中的《炉石传说》窗口，请打开炉石并进入竞技场 3 选 1 选牌界面后再按 Ctrl+Shift+S"
            .to_string()
    })?;

    if !hs.is_foreground {
        return Err("请切回炉石后按 Ctrl+Shift+S 识别当前选牌".into());
    }
    if hs.is_minimized || hs.rect.width() < 400 || hs.rect.height() < 300 {
        return Err("《炉石传说》窗口当前处于最小化或尺寸异常状态，请还原游戏窗口后再试".to_string());
    }

    let strip_rect = region(hs.client, -0.158, 0.36, 0.77, 0.37);

    // 1. 优先尝试若配置了多模态视觉大模型，直接识别整条 3 选 1 截图（准确率极高）
    if llm_cfg.enabled && !llm_cfg.vision_model.trim().is_empty() {
        if let Ok((bgra, w, h)) = capture_screen_region_bgra(strip_rect) {
            if let Ok(png_bytes) = encode_bgra_to_png(&bgra, w, h) {
                if let Ok((names, full_comment)) =
                    llm::recognize_arena_with_vision(llm_cfg, &png_bytes, class_cn(hero_class))
                {
                    let mut matched = Vec::new();
                    for name in &names {
                        if let Some((c, _)) = db.match_best_ocr(name, hero_class) {
                            matched.push(c);
                        }
                    }
                    if matched.len() == 3 && names.len() == 3 {
                        return Ok(ArenaOcrResult {
                            cards: matched,
                            raw_texts: names,
                            summary_note: format!(
                                "已通过视觉模型（{}）识别竞技场候选卡",
                                llm_cfg.vision_model
                            ),
                            vision_comment: full_comment,
                        });
                    }
                }
            }
        }
    }

    read_candidates(db, hs.client, hero_class)
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftPrompt {
    Single,
    Team,
}
pub fn draft_prompt(client: WindowRect) -> Option<DraftPrompt> {
    let strip = Strip::capture(region(client, -0.161, 0.132, 0.410, 0.040)).ok()?;
    let white = strip
        .pixels
        .chunks_exact(4)
        .filter(|p| p[..3].iter().all(|&v| v > 180))
        .count();
    if white * 100 < strip.pixels.len() / 4 {
        return None;
    }
    let prompt = compact(&strip.read(0., 155).unwrap_or_default());

    classify_prompt(&prompt)
}

fn classify_prompt(prompt: &str) -> Option<DraftPrompt> {
    if !(prompt.contains("为你") || prompt.contains("套牌") || prompt.contains("选择")) {
        return None;
    }
    if prompt.contains("传说") || prompt.contains("团队") {
        Some(DraftPrompt::Team)
    } else if prompt.contains('张') {
        Some(DraftPrompt::Single)
    } else {
        None
    }
}
#[cfg(test)]
pub fn has_draft_prompt(client: WindowRect) -> bool {
    draft_prompt(client).is_some()
}

pub fn read_candidates(db: &CardDb, client: WindowRect, hero_class: &str) -> Result<ArenaOcrResult, String> {
    let (slots, raw_texts) = scan_draft(db, client, hero_class, None)?;
    let cards = slots
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("还有候选牌未识别，请移开遮挡或重试")?;
    Ok(ArenaOcrResult {
        cards,
        raw_texts,
        summary_note: "本地识别 · 已核对三张候选牌".into(),
        vision_comment: String::new(),
    })
}

pub type DraftSlots = [Option<Card>; 3];

const DRAFT_X: [f32; 3] = [-0.415, -0.158, 0.100];

fn hero_class_in(text: &str) -> Option<&'static str> {
    use crate::ai::picks::heroes::CLASSES;
    let text = compact(text);
    let names = [
        "加尔鲁什",
        "萨尔",
        "瓦莉拉",
        "乌瑟尔",
        "雷克萨",
        "玛法里奥",
        "古尔丹",
        "吉安娜",
        "安度因",
        "伊利丹",
        "阿尔萨斯",
    ];
    let mut matches = CLASSES.into_iter().zip(names).filter(|(class, name)| {
        text.contains(class_cn(class))
            || text.contains(*name)
            || (*class == "SHAMAN" && text.contains("萨满"))
            || (*class == "DEATHKNIGHT" && text.contains("巫妖王"))
    });
    let (class, _) = matches.next()?;
    matches.next().is_none().then_some(class)
}

pub fn scan_heroes(client: WindowRect) -> [String; 3] {
    let options = DRAFT_X.map(|x| {
        let strip = Strip::capture(region(client, x, 0.466, 0.25, 0.32)).ok()?;
        // 白色描边文字和浅底深色职业名分两次读取，避免把卡名当职业。
        [155, 0]
            .into_iter()
            .find_map(|threshold| hero_class_in(&strip.read(0., threshold).ok()?))
    });
    options.map(|class| {
        class
            .filter(|_| options.iter().filter(|&&c| c == class).count() == 1)
            .unwrap_or_default()
            .to_string()
    })
}

// 只保留三条卡名的分块亮度，避开会动的金卡插画、边缘高光及下方助手标签。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftFrame {
    bands: [[u8; 32 * 8]; 3],
    tooltip: [bool; 3],
}

impl DraftFrame {
    fn same_band(&self, other: &Self, slot: usize) -> bool {
        let a = &self.bands[slot];
        let b = &other.bands[slot];
        let delta: usize = a.iter().zip(b).map(|(&x, &y)| x.abs_diff(y) as usize).sum();
        delta <= 12 * a.len()
    }

    pub fn matches(&self, other: &Self) -> bool {
        (0..3).all(|i| self.same_band(other, i))
    }

    // 只有已确认的结果才能在单个卡名被游戏灰色关键词框盖住时保留。
    // OCR 提交仍使用三处严格匹配，其他任一位置变化立即撤下。
    pub fn covered_by_tooltip(&self, now: &Self) -> bool {
        now.tooltip.iter().filter(|&&v| v).count() == 1
            && (0..3).all(|i| now.tooltip[i] || self.same_band(now, i))
    }

    pub fn same_picked_offer(&self, now: &Self) -> bool {
        self.matches(now) || self.covered_by_tooltip(now) || now.covered_by_tooltip(self)
    }

    pub fn obscured(&self, slot: usize) -> bool {
        self.tooltip[slot]
    }
}

pub fn draft_frame(client: WindowRect) -> Option<DraftFrame> {
    let mut frame = DraftFrame {
        bands: [[0; 32 * 8]; 3],
        tooltip: [false; 3],
    };
    for (slot, x) in DRAFT_X.into_iter().enumerate() {
        let band = &mut frame.bands[slot];
        let strip = Strip::capture(region(client, x, 0.368, 0.15, 0.038)).ok()?;
        let dark_gray = strip
            .pixels
            .chunks_exact(4)
            .filter(|p| (25..=115).contains(&p[1]) && p[0].abs_diff(p[2]) <= 22 && p[1].abs_diff(p[2]) <= 16)
            .count();
        frame.tooltip[slot] = dark_gray * 100 > (strip.pixels.len() / 4) * 55;
        let (w, h) = (strip.w as usize, strip.h as usize);
        if w < 32 || h < 8 {
            return None;
        }
        for (i, cell) in band.iter_mut().enumerate() {
            let (gx, gy) = (i % 32, i / 32);
            let (left, right) = (gx * w / 32, (gx + 1) * w / 32);
            let (top, bottom) = (gy * h / 8, (gy + 1) * h / 8);
            let mut sum = 0u32;
            for y in top..bottom {
                for x in left..right {
                    sum += strip.pixels[4 * (y * w + x) + 1] as u32;
                }
            }
            *cell = (sum / ((right - left) * (bottom - top)) as u32) as u8;
        }
    }
    Some(frame)
}

/// 在同一次选牌内按原位置补识，避免缺牌时移动其他牌的选取率。
pub fn scan_draft(
    db: &CardDb,
    client: WindowRect,
    hero_class: &str,
    previous: Option<&DraftSlots>,
) -> Result<(DraftSlots, Vec<String>), String> {
    let mut slots = previous.cloned().unwrap_or_default();
    let mut raw = vec![String::new(); 3];
    let mut captured = Vec::new();
    for (i, x) in DRAFT_X.into_iter().enumerate() {
        if slots[i].is_some() {
            continue;
        }
        captured.push((
            i,
            Strip::capture(region(client, x, 0.368, 0.186, 0.064))?,
            Strip::capture(region(client, x, 0.447, 0.170, 0.079))?,
        ));
    }
    for (i, title, body) in captured {
        // 先还原斜卷轴字形，并去掉羊皮纸底色。保留法术横幅与原图识别作为互补。
        let rules = body.body_text()?;
        let mut names = vec![title.minion_title()?, title.read_banner()?, title.read(0.35, 85)?];
        slots[i] = db.match_draft(&names, &rules, hero_class);
        if slots[i].is_none() {
            let original = recognize_bgra_with_winrt_ocr(&body.pixels, body.w, body.h)?;
            names.push(title.read(0.23, 105)?);
            slots[i] = db.match_draft(&names, &original, hero_class);
        }
        if slots[i].is_none() {
            // 字符被拆散时，再用独立读到的费用、攻击和生命交叉验证。数字不单独决定卡名。
            let x = DRAFT_X[i];
            let stats = read_numbers(client, x);
            if stats.iter().flatten().count() >= 2 {
                slots[i] = db.match_minion(&names, &rules, hero_class, stats);
            }
        }
        raw[i] = compact(&names[0]);
    }
    Ok((slots, raw))
}

pub fn visible_count(client: WindowRect) -> Option<usize> {
    let strip = Strip::capture(region(client, 0.440, 0.922, 0.068, 0.024)).ok()?;
    [155, 120, 180].into_iter().find_map(|threshold| {
        let raw = strip.read(0., threshold).ok()?.replace(' ', "");
        let (n, total) = raw.split_once('/')?;
        (total == "30")
            .then(|| n.parse::<usize>().ok().filter(|n| *n <= 30))
            .flatten()
    })
}

// 卡牌数量读不到时，仅在完整的开局四张团队都可见且下方为空时恢复。
pub fn read_confirmed_team(
    db: &CardDb,
    client: WindowRect,
    draft: &crate::gamestate::ArenaDraftState,
) -> Option<Vec<Card>> {
    let total = visible_count(client);
    if let Some(n) = total {
        if n <= draft.picked_cards.len() || n > draft.picked_cards.len() + 4 {
            return None;
        }
    } else if !draft.picked_cards.is_empty() {
        return None;
    }
    let cards = reconcile_visible_deck(db, client, draft, total.unwrap_or(4))?;
    if total.is_none() && !compact(&deck_label(client, 4)?.label(120).ok()?).is_empty() {
        return None;
    }
    Some(cards)
}

fn deck_label(client: WindowRect, i: usize) -> Option<Strip> {
    #[cfg(test)]
    let fixture = tests::IMAGE.with(|img| img.borrow().is_some());
    #[cfg(not(test))]
    let fixture = false;
    if !fixture && !find_hearthstone_window().is_some_and(|h| h.is_foreground && h.client == client) {
        return None;
    }
    let y = 0.101 + 0.0376 * i as f32;
    Strip::capture(region(client, 0.488, y, 0.165, 0.023)).ok()
}

// 只对日志中已经出现的牌尝试去除姓名前多读的一位数字。
// “1医息的焰喉”→“医息的焰喉”，仍需通过卡库相似度和第二候选差值检查。
fn label_query<'a>(text: &'a str, known: &[Card], clicked: &[String], db: &CardDb) -> &'a str {
    let Some(rest) = text.strip_prefix(|c: char| c.is_ascii_digit()) else {
        return text;
    };
    let len = rest.chars().count();
    if len < 4 {
        return text;
    }
    let matches = |card: &Card| {
        let name = compact(&card.name);
        !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().count() == len
            && name.chars().zip(rest.chars()).filter(|(a, b)| a != b).count() <= 1
    };
    if known.iter().any(matches)
        || clicked
            .iter()
            .filter_map(|id| db.get_by_id(id))
            .any(|c| matches(&c))
    {
        rest
    } else {
        text
    }
}

pub fn reconcile_visible_deck(
    db: &CardDb,
    client: WindowRect,
    draft: &crate::gamestate::ArenaDraftState,
    total: usize,
) -> Option<Vec<Card>> {
    let known = &draft.picked_cards;
    if total == known.len() || !(1..=21).contains(&total) || total.abs_diff(known.len()) > 4 {
        return None;
    }
    let mut cards = Vec::<Card>::new();
    for i in 0..total {
        let strip = deck_label(client, i)?;
        let mut best = None;
        let mut high = 0.;
        for threshold in [120, 75, 145] {
            let text = compact(strip.label(threshold).ok()?.lines().next().unwrap_or_default());
            if text.chars().count() < 2 {
                continue;
            }
            let text = label_query(&text, known, &draft.team_clicks, db);
            let hits = db.search(text, &draft.hero_class, 3);
            let Some(hit) = hits.first() else {
                continue;
            };
            let existing = known.iter().find(|c| c.name == hit.card.name);
            let clicked = draft.team_clicks.contains(&hit.card.id);
            let runner = hits.get(1).map_or(0., |h| h.score);
            // 短名被包含在别的卡名中（例如“苦工”）不算精确命中。
            if hit.score < 0.999
                && (!(existing.is_some() || clicked)
                    || hit.score < 0.70
                    || hit.score - runner < 0.12
                    || text
                        .chars()
                        .count()
                        .abs_diff(compact(&hit.card.name).chars().count())
                        > 1)
            {
                continue;
            }
            if hit.score > high {
                best = Some(existing.cloned().unwrap_or_else(|| hit.card.clone()));
                high = hit.score;
            }
            if high >= 0.999 {
                break;
            }
        }
        let card = best?;
        if cards.last().is_some_and(|prev| prev.cost > card.cost) || cards.iter().any(|c| c.name == card.name)
        {
            return None;
        }
        let copies = known.iter().filter(|c| c.id == card.id).count().max(1);
        cards.extend(std::iter::repeat_n(card, copies));
        if cards.len() >= total {
            break;
        }
    }
    if cards.len() != total || !known.iter().all(|old| cards.iter().any(|c| c.id == old.id)) {
        return None;
    }
    if !draft.team_clicks.is_empty() {
        if !cards.iter().any(|c| draft.team_clicks.contains(&c.id)) {
            return None;
        }
    } else if known.is_empty() {
        return None;
    }
    Some(cards)
}

/// 将 BGRA 像素编码为紧凑 PNG（仅在启用多模态视觉大模型时使用）
pub(crate) fn encode_bgra_to_png(bgra: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut rgba = vec![0u8; bgra.len()];
    for (src, dst) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        dst[0] = src[2]; // R
        dst[1] = src[1]; // G
        dst[2] = src[0]; // B
        dst[3] = 255; // A
    }
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("初始化 PNG 编码器失败: {}", e))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("写入 PNG 图像数据失败: {}", e))?;
    }
    Ok(buf)
}

#[cfg(windows)]
fn capture_screen_region_bgra(rect: WindowRect) -> Result<(Vec<u8>, u32, u32), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
    };

    let w = rect.width();
    let h = rect.height();
    if w <= 8 || h <= 8 {
        return Err("截屏区域尺寸无效".to_string());
    }

    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return Err("获取屏幕设备上下文失败".to_string());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(HWND::default(), screen_dc);
            return Err("创建兼容内存 DC 失败".to_string());
        }
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return Err("创建兼容位图失败".to_string());
        }
        let old = SelectObject(mem_dc, bmp);
        let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, rect.left, rect.top, SRCCOPY);
        if blt_ok.is_err() {
            SelectObject(mem_dc, old);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return Err("屏幕区域抓取失败（请确认炉石处于无边框窗口化或窗口模式）".to_string());
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // 负高度表示自顶向下 BGRA 排布，直接兼容 WinRT SoftwareBitmap
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
        SelectObject(mem_dc, old);
        let lines = GetDIBits(
            mem_dc,
            bmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        if lines == 0 {
            return Err("提取位图像素数据失败".to_string());
        }
        // 将 Alpha 置为 255，保证 WinRT Premultiplied 格式颜色正常
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok((pixels, w as u32, h as u32))
    }
}

#[cfg(not(windows))]
fn capture_screen_region_bgra(_rect: WindowRect) -> Result<(Vec<u8>, u32, u32), String> {
    Err("当前仅在 Windows 平台支持截屏识卡".to_string())
}

/// 调用 Windows 10/11 原生离线 WinRT `Windows.Media.Ocr` 引擎识别内存中的 BGRA 图像
#[cfg(windows)]
pub fn recognize_bgra_with_winrt_ocr(bgra: &[u8], width: u32, height: u32) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;

    let buffer = CryptographicBuffer::CreateFromByteArray(bgra)
        .map_err(|e| format!("创建 WinRT 图像缓冲区失败: {}", e))?;

    let bitmap =
        SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width as i32, height as i32)
            .map_err(|e| format!("构建 WinRT SoftwareBitmap 失败: {}", e))?;

    // 优先使用简体中文 OCR 语言包，若系统未装简体中文包则回退至系统默认用户语言
    let engine = Language::CreateLanguage(&HSTRING::from("zh-Hans-CN"))
        .ok()
        .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
        .ok_or_else(|| {
            "初始化 Windows 原生 OCR 引擎失败（请在 Windows 设置中确认已安装简体中文语言包）".to_string()
        })?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("启动离线中文 OCR 识别失败: {}", e))?
        .get()
        .map_err(|e| format!("等待离线中文 OCR 识别结果失败: {}", e))?;

    let mut lines_out = Vec::new();
    if let Ok(lines) = result.Lines() {
        if let Ok(cnt) = lines.Size() {
            for i in 0..cnt {
                if let Ok(line) = lines.GetAt(i) {
                    if let Ok(txt) = line.Text() {
                        lines_out.push(txt.to_string_lossy());
                    }
                }
            }
        }
    }
    if lines_out.is_empty() {
        let all = result.Text().map_err(|e| format!("读取 OCR 文本失败: {}", e))?;
        return Ok(all.to_string_lossy());
    }
    Ok(lines_out.join("\n"))
}

#[cfg(not(windows))]
pub fn recognize_bgra_with_winrt_ocr(_bgra: &[u8], _width: u32, _height: u32) -> Result<String, String> {
    Err("仅支持在 Windows 平台调用 WinRT OCR".to_string())
}

// 以游戏客户区高度为基准，避免窗口边框、系统缩放和宽屏黑边影响坐标。
fn region(client: WindowRect, x: f32, y: f32, w: f32, h: f32) -> WindowRect {
    let unit = client.height() as f32;
    let left = client.left + client.width() / 2 + ((x - w / 2.) * unit).round() as i32;
    let top = client.top + ((y - h / 2.) * unit).round() as i32;
    WindowRect {
        left,
        top,
        right: left + (w * unit).round() as i32,
        bottom: top + (h * unit).round() as i32,
    }
}

fn read_numbers(client: WindowRect, x: f32) -> [Option<i32>; 3] {
    [(x - 0.091, 0.232), (x - 0.086, 0.496), (x + 0.097, 0.496)]
        .map(|(x, y)| Strip::capture(region(client, x, y, 0.046, 0.048)).ok()?.digit())
}

struct Strip {
    pixels: Vec<u8>,
    w: u32,
    h: u32,
}
impl Strip {
    fn capture(rect: WindowRect) -> Result<Self, String> {
        #[cfg(test)]
        if let Some(strip) = tests::crop(rect) {
            return Ok(strip);
        }
        let (pixels, w, h) = capture_screen_region_bgra(rect)?;
        Ok(Self { pixels, w, h })
    }

    // 过滤彩色卡图，截到卡名与右侧插画之间的空隙。避免将卡图或数量当成汉字。
    fn label(&self, threshold: u8) -> Result<String, String> {
        let w = self.w as usize;
        let h = self.h as usize;
        let mut bw = vec![255u8; w * h];
        for (i, p) in self.pixels.chunks_exact(4).enumerate() {
            let lo = p[0].min(p[1]).min(p[2]);
            let hi = p[0].max(p[1]).max(p[2]);
            if hi - lo < 35 {
                bw[i] = 255 - ((lo as i32 - threshold as i32) * 3 + 128).clamp(0, 255) as u8;
            }
        }
        let mut last = 0;
        for x in 0..w {
            if x > last + h / 3 && last > 0 {
                break;
            }
            if (0..h).filter(|y| bw[y * w + x] < 130).count() >= 2 {
                last = x;
            }
        }
        let width = last + 25;
        let height = h + 24;
        let mut out = vec![255u8; width * height * 4];
        for y in 0..h {
            for x in 0..=last {
                let i = ((y + 12) * width + x + 12) * 4;
                out[i..i + 3].fill(bw[y * w + x]);
            }
        }
        recognize_bgra_with_winrt_ocr(&out, width as u32, height as u32)
    }
    // 提取白色数字的最大连通区域，归一化为 12 × 16 的占用网格。
    fn mask(&self) -> Option<[u16; 16]> {
        let w = self.w as usize;
        let h = self.h as usize;
        let mut white = self
            .pixels
            .chunks_exact(4)
            .map(|p| p[..3].iter().all(|&v| v >= 204))
            .collect::<Vec<_>>();
        let mut main = vec![];
        for i in 0..white.len() {
            if !white[i] {
                continue;
            }
            let mut shape = vec![i];
            white[i] = false;
            let mut cursor = 0;
            while cursor < shape.len() {
                let j = shape[cursor];
                cursor += 1;
                for k in [j.wrapping_sub(1), j + 1, j.wrapping_sub(w), j + w] {
                    if k < white.len() && white[k] && (k % w).abs_diff(j % w) <= 1 {
                        white[k] = false;
                        shape.push(k);
                    }
                }
            }
            if shape.len() > main.len() {
                main = shape;
            }
        }
        if main.len() < w * h / 16 {
            return None;
        }
        let x = main.iter().map(|i| i % w).min()?;
        let y = main.iter().map(|i| i / w).min()?;
        let width = main.iter().map(|i| i % w).max()? + 1 - x;
        let height = main.iter().map(|i| i / w).max()? + 1 - y;
        if height < h / 2 || width < w / 5 || width > height + height / 4 {
            return None;
        }
        let mut count = [0u32; 192];
        for i in main {
            count[(i / w - y) * 16 / height * 12 + (i % w - x) * 12 / width] += 1;
        }
        let mut mask = [0u16; 16];
        for (i, n) in count.iter().enumerate() {
            if *n as usize * 384 >= height * width {
                mask[i / 12] |= 1 << (i % 12);
            }
        }
        Some(mask)
    }
    fn digit(&self) -> Option<i32> {
        // 由已核对的游戏截图提取。缺少样本的字形、两位数和分不清的笔画均不猜。
        const DIGITS: [(i32, [u16; 16]); 7] = [
            (
                1,
                [
                    0x300, 0x3e0, 0x3ff, 0x3ff, 0x3f8, 0x3f8, 0x3f8, 0x3f8, 0x3f8, 0x3f8, 0x3f8, 0x3f8,
                    0x3f8, 0x3fc, 0x7fe, 0xfff,
                ],
            ),
            (
                2,
                [
                    0x1f0, 0x7fc, 0x7c6, 0xf87, 0xf8f, 0xf9f, 0x79f, 0x39e, 0x3cc, 0x1c0, 0xe0, 0x430, 0x7fc,
                    0x7fe, 0x7fe, 0x400,
                ],
            ),
            (
                3,
                [
                    0xc, 0x7fe, 0x7fe, 0x3fe, 0x1c2, 0xe0, 0x3f0, 0x7f8, 0xff8, 0xf80, 0xf00, 0xe04, 0x70e,
                    0x7bf, 0x1ff, 0x78,
                ],
            ),
            (
                4,
                [
                    0x300, 0x380, 0x3c0, 0x3e0, 0x3f0, 0x3f0, 0x3d8, 0x3cc, 0x3c6, 0x3c2, 0xfff, 0x7ff,
                    0x7c0, 0x3c0, 0x7c0, 0x7e0,
                ],
            ),
            (
                5,
                [
                    0x7f8, 0x7f8, 0x7fc, 0xc, 0xc, 0xee, 0x3fe, 0x7fe, 0xfce, 0xe00, 0xe00, 0xe0c, 0x63e,
                    0x7ff, 0x3fe, 0xf8,
                ],
            ),
            (
                7,
                [
                    0x6, 0xffe, 0xfff, 0x7ff, 0x703, 0x380, 0x3c0, 0x1e0, 0x1e0, 0x1f0, 0xf8, 0xf8, 0xf8,
                    0xfc, 0xfc, 0xfc,
                ],
            ),
            (
                8,
                [
                    0x1f0, 0x3fc, 0x78e, 0x70e, 0x61e, 0x77e, 0x3fc, 0x3fc, 0x7fc, 0xfc6, 0xf07, 0xe0f,
                    0xe1f, 0x77f, 0x3fe, 0xf8,
                ],
            ),
        ];
        let mask = self.mask()?;
        let mut matches = DIGITS.iter().filter(|(_, sample)| {
            mask.iter()
                .zip(sample)
                .map(|(x, y)| (x ^ y).count_ones())
                .sum::<u32>()
                <= 18
        });
        let digit = matches.next()?.0;
        matches.next().is_none().then_some(digit)
    }

    // 随从卡名从左下向右上倾斜，且字形被横向拉宽。沿卷轴取样，压回近方形汉字。
    fn minion_title(&self) -> Result<String, String> {
        let w = self.w as usize;
        let h = self.h as usize;
        let width = (self.w as f32 * 0.78).round() as usize;
        let span = w * 11 / 100;
        let mut out = vec![255u8; (width + 32) * (span + 32) * 4];
        for x in 0..width {
            let dx = x as f32 / width as f32 - 0.5;
            let offset = (h as f32 * 0.52 + (dx * dx * 0.24 - dx * 0.14) * w as f32).round() as isize
                - span as isize / 2;
            let sx = x * w / width;
            for y in 0..span {
                let sy = y as isize + offset;
                if sy < 0 || sy >= h as isize {
                    continue;
                }
                let k = (sy as usize * w + sx) * 4;
                let p = &self.pixels[k..k + 3];
                let low = p[0].min(p[1]).min(p[2]);
                let high = p[0].max(p[1]).max(p[2]);
                if high - low > 36 {
                    continue;
                }
                let dest = ((y + 16) * (width + 32) + x + 16) * 4;
                out[dest..dest + 3].fill(255 - ((low as i32 - 110) * 3 + 128).clamp(0, 255) as u8);
            }
        }
        recognize_bgra_with_winrt_ocr(&out, (width + 32) as u32, (span + 32) as u32)
    }
    // 正文的深色笔画与浅棕色底纹在红色通道反差最大。补白以保留居中的短行。
    fn body_text(&self) -> Result<String, String> {
        let w = self.w as usize;
        let h = self.h as usize;
        let mut out = vec![255u8; (w + 32) * (h + 32) * 4];
        for (i, p) in self.pixels.chunks_exact(4).enumerate() {
            let dest = ((i / w + 16) * (w + 32) + i % w + 16) * 4;
            out[dest..dest + 3].fill(((p[2] as i32 - 80) * 4 + 128).clamp(0, 255) as u8);
        }
        recognize_bgra_with_winrt_ocr(&out, (w + 32) as u32, (h + 32) as u32)
    }

    // 按笔画定位弧形标题，法术和随从卷轴高度不同。
    fn read_banner(&self) -> Result<String, String> {
        let w = self.w as usize;
        let h = self.h as usize;
        let mut ink = vec![0u8; w * h];
        let mut density = vec![0usize; h];
        for x in 0..w {
            let dx = x as f32 / w as f32 - 0.5;
            let offset = (dx * dx * 0.33 * w as f32).round() as usize;
            for y in h / 5..h.saturating_sub(offset) {
                let i = ((y + offset) * w + x) * 4;
                let p = &self.pixels[i..i + 3];
                let low = p[0].min(p[1]).min(p[2]);
                let high = p[0].max(p[1]).max(p[2]);
                if high - low > 36 || low < 65 {
                    continue;
                }
                let strength = ((low as i32 - 80) * 3 + 75).clamp(0, 255) as u8;
                ink[y * w + x] = strength;
                density[y] += strength as usize;
            }
        }
        let span = (w * 9 / 100).min(h);
        if span == 0 {
            return Ok(String::new());
        }
        let top = (h / 5..h * 3 / 5)
            .filter(|&t| t + span <= h)
            .max_by_key(|&t| density[t..t + span].iter().sum::<usize>())
            .unwrap_or(0);
        let mut output = vec![255u8; (w + 32) * (span + 32) * 4];
        for y in 0..span {
            for x in 0..w {
                let dest = ((y + 16) * (w + 32) + x + 16) * 4;
                output[dest..dest + 3].fill(255 - ink[(y + top) * w + x]);
            }
        }
        recognize_bgra_with_winrt_ocr(&output, (w + 32) as u32, (span + 32) as u32)
    }

    fn read(&self, curve: f32, threshold: u8) -> Result<String, String> {
        let h = if curve > 0. { self.w / 8 } else { self.h };
        let mut output = vec![255; ((self.w + 24) * (h + 24) * 4) as usize];
        for x in 0..self.w {
            let dx = x as f32 / self.w as f32 - 0.5;
            let offset =
                (self.h as f32 * 0.5 - h as f32 * 0.5 + dx * dx * curve * self.w as f32).round() as i32;
            for y in 0..h {
                let sy = y as i32 + offset;
                if sy < 0 || sy >= self.h as i32 {
                    continue;
                }
                let src = ((sy as u32 * self.w + x) * 4) as usize;
                let v = self.pixels[src..src + 3].iter().copied().min().unwrap();
                let dest = (((y + 12) * (self.w + 24) + x + 12) * 4) as usize;
                let ink = if threshold == 0 {
                    255 - v
                } else {
                    255 - ((v as i32 - threshold as i32) * 4 + 128).clamp(0, 255) as u8
                };
                output[dest..dest + 3].fill(ink);
            }
        }
        recognize_bgra_with_winrt_ocr(&output, self.w + 24, h + 24)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    thread_local! {pub(super) static IMAGE:RefCell<Option<Strip>>=const {RefCell::new(None)};}
    pub(super) fn crop(rect: WindowRect) -> Option<Strip> {
        IMAGE.with(|img| {
            let img = img.borrow();
            let src = img.as_ref()?;
            if rect.top < 0 || rect.left < 0 || rect.bottom > src.h as i32 || rect.right > src.w as i32 {
                // 裁剪截图不包含套牌计数等边缘区域，不能回退到桌面截屏。
                return Some(Strip {
                    pixels: vec![0; (rect.width() * rect.height() * 4) as usize],
                    w: rect.width() as u32,
                    h: rect.height() as u32,
                });
            }
            let mut pixels = Vec::new();
            for y in rect.top..rect.bottom {
                let pos = ((y as u32 * src.w + rect.left as u32) * 4) as usize;
                pixels.extend_from_slice(&src.pixels[pos..pos + rect.width() as usize * 4]);
            }
            Some(Strip {
                pixels,
                w: rect.width() as u32,
                h: rect.height() as u32,
            })
        })
    }
    fn set_image() {
        load_image("HEARTHLEDGER_SCREENSHOT");
    }
    pub(crate) fn load_image(key: &str) {
        let data = std::fs::read(std::env::var(key).unwrap()).unwrap();
        let mut reader = png::Decoder::new(data.as_slice()).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut buf).unwrap();
        let pixels = buf[..frame.buffer_size()]
            .chunks_exact(frame.color_type.samples())
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect();
        IMAGE.with(|v| {
            v.replace(Some(Strip {
                pixels,
                w: frame.width,
                h: frame.height,
            }))
        });
    }
    #[test]
    fn hero_names_and_class_labels_must_be_unambiguous() {
        assert_eq!(hero_class_in("吉 安 娜 · 普罗德摩尔\n法 师"), Some("MAGE"));
        assert_eq!(hero_class_in("死亡 骑士"), Some("DEATHKNIGHT"));
        assert_eq!(hero_class_in("雷克萨"), Some("HUNTER"));
        assert_eq!(hero_class_in("萨尔\n萨满祭司"), Some("SHAMAN"));
        assert_eq!(hero_class_in("战士 术士"), None);
        assert_eq!(hero_class_in("选择英雄"), None);
    }

    #[test]
    #[ignore = "需要一张选英雄画面及从左到右的职业代号"]
    fn hero_screenshot() {
        use windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        set_image();
        let client = IMAGE.with(|img| {
            let src = img.borrow();
            let src = src.as_ref().unwrap();
            WindowRect {
                left: 0,
                top: 0,
                right: src.w as i32,
                bottom: src.h as i32,
            }
        });
        let found = scan_heroes(client);
        unsafe { CoUninitialize() };
        assert_eq!(found.join(","), std::env::var("HEARTHLEDGER_HEROES").unwrap());
    }

    #[test]
    fn draft_frame_requires_all_three_banners() {
        let old = DraftFrame {
            bands: [[80; 256]; 3],
            tooltip: [false; 3],
        };
        let mut next = DraftFrame {
            bands: [[84; 256]; 3],
            tooltip: [false; 3],
        };
        assert!(old.matches(&next));
        for i in 0..3 {
            next.bands[i] = [165; 256];
            assert!(!old.matches(&next));
            assert!(!old.covered_by_tooltip(&next));
            next.tooltip[i] = true;
            assert!(old.covered_by_tooltip(&next));
            next.bands[(i + 1) % 3] = [155; 256];
            assert!(!old.covered_by_tooltip(&next));
            next = old.clone();
        }
    }

    #[test]
    fn team_and_single_prompts() {
        assert_eq!(
            classify_prompt("为你的套片卑远搽一个传说团队"),
            Some(DraftPrompt::Team)
        );
        assert_eq!(classify_prompt("为你的套牌选择一张牌"), Some(DraftPrompt::Single));
        assert_eq!(classify_prompt("选择一位英雄"), None);
    }
    #[test]
    #[ignore = "需要炉石在前台选牌，设置 HEARTHLEDGER_HERO 为当前职业"]
    fn current_offers() {
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let hero = std::env::var("HEARTHLEDGER_HERO").unwrap();
        let db = CardDb::new(std::path::Path::new("target/release/data"));
        let client = find_hearthstone_window()
            .filter(|h| h.is_foreground && !h.is_minimized)
            .unwrap()
            .client;
        eprintln!(
            "client={client:?} {:?} count={:?}",
            draft_prompt(client),
            visible_count(client)
        );
        let (cards, _) = scan_draft(&db, client, &hero, None).unwrap();
        eprintln!("{:?}", cards.each_ref().map(|c| c.as_ref().map(|v| &v.name)));
        assert!(cards.iter().all(Option::is_some));
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    fn leading_noise_requires_logged_evidence() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        let known = [Card {
            name: "偃息的焰喉".into(),
            ..Default::default()
        }];
        assert_eq!(label_query("1医息的焰喉", &known, &[], &db), "医息的焰喉");
        assert_eq!(label_query("1医息的焰喉", &[], &[], &db), "1医息的焰喉");
        assert_eq!(label_query("1區思的焰喉", &known, &[], &db), "1區思的焰喉");
    }
    #[test]
    #[ignore = "仅在战士开局已选焰喉团队且炉石前台时运行"]
    fn live_team_labels() {
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let client = find_hearthstone_window()
            .filter(|h| h.is_foreground)
            .unwrap()
            .client;
        let db = CardDb::new(std::path::Path::new("target/release/data"));
        let mut tr = crate::gamestate::GameTracker::new(vec![]);
        tr.reset_arena_draft("WARRIOR");
        tr.arena_draft.team_clicks = ["TTN_415", "VAC_955", "WW_375"].map(String::from).to_vec();
        let cards = read_confirmed_team(&db, client, &tr.arena_draft).unwrap();
        assert_eq!(
            cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["WW_001", "WW_380", "WW_334", "WW_375"]
        );
    }
    #[test]
    #[ignore = "已选套牌截图"]
    fn team_screenshot() {
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        set_image();
        let db = CardDb::new(std::path::Path::new("target/release/data"));
        let client = WindowRect {
            left: 6,
            top: 29,
            right: 3820,
            bottom: 2039,
        };
        let mut tr = crate::gamestate::GameTracker::new(vec![]);
        tr.reset_arena_draft("HUNTER");
        for cid in [
            "TTN_090", "TIME_042", "TIME_042", "WW_379", "TIME_042", "WW_379", "TTN_090", "TTN_090",
            "TIME_042", "TTN_090",
        ] {
            crate::parser::arena::parse_arena_log_line(
                &format!("Client chooses: 卡牌 ({cid})"),
                &mut tr,
                &db,
            );
        }
        assert!(tr.arena_draft.picked_cards.is_empty());
        let (slots, _) = scan_draft(&db, client, "HUNTER", None).unwrap();
        assert_eq!(
            slots.each_ref().map(|c| c.as_ref().map(|v| v.name.as_str())),
            [Some("灭世信徒"), Some("戮屠末日巨口"), Some("永世巫师")]
        );
        for dx in [0, 1, -2] {
            let rect = WindowRect {
                left: client.left + dx,
                right: client.right + dx,
                ..client
            };
            let cards = reconcile_visible_deck(&db, rect, &tr.arena_draft, 4).expect("应确认四张实际入牌");
            eprintln!("dx={dx} {:?}", cards.iter().map(|c| &c.name).collect::<Vec<_>>());
            assert_eq!(
                cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
                ["WORK_041", "TIME_EVENT_997", "VAC_529", "TTN_090"]
            );
        }
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    #[ignore = "需要竞技场截图与官方卡库"]
    fn miner_screenshot() {
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        set_image();
        let db = CardDb::new(std::path::Path::new("target/release/data"));
        for (center, top, height) in [(1381, -248, 2010), (1383, -255, 2024), (1379, -247, 2009)] {
            let client = WindowRect {
                left: 0,
                top,
                right: center * 2,
                bottom: top + height,
            };
            let (slots, _) = scan_draft(&db, client, "HUNTER", None).unwrap();
            let cards = slots
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .expect("三张候选牌都应识别");
            let names = cards.iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
            eprintln!("{center} {names:?}");
            assert_eq!(names, ["符文供能魔像", "狗头人矿工", "天降蛛群"]);
            assert_eq!(cards[1].id, "WW_001");
            let stats = read_numbers(client, -0.158);
            assert_eq!(stats, [Some(2), Some(1), Some(1)]);
            assert_eq!(read_numbers(client, -0.415), [Some(4), Some(4), Some(4)]);
            assert_eq!(read_numbers(client, 0.100), [Some(3), None, None]);
            let broken = ["狗头丿石广工".to_string()];
            assert_eq!(
                db.match_minion(&broken, "发掘一个藏", "HUNTER", stats)
                    .unwrap()
                    .id,
                "WW_001"
            );
            assert!(db.match_minion(&[], "战吼", "HUNTER", stats).is_none());
            let mut tr = crate::gamestate::GameTracker::new(vec![]);
            tr.reset_arena_draft("HUNTER");
            // 回放第十二选，校验选取率仍在各自的槽位上。
            for id in [
                "WORK_041",
                "TIME_EVENT_997",
                "VAC_529",
                "TTN_090",
                "END_013",
                "TTN_081",
                "BE_730",
                "TTN_714",
                "TTN_733",
                "VAC_960",
                "WW_806",
            ] {
                tr.pick_arena_card(db.get_by_id(id).unwrap());
            }
            tr.set_arena_choices("HUNTER", cards, String::new());
            let advice = crate::ai::arena::evaluate_arena_draft(&tr.snapshot(&db));
            assert_eq!(advice.arena_picks.len(), 3);
            if std::env::var_os("HEARTHLEDGER_TEST_FEED").is_some() {
                let stats = crate::ai::picks::PickStats::fetch("target/release/data", false, "HUNTER", false);
                let weighted = crate::ai::arena::evaluate_with_stats(&tr.snapshot(&db), &stats);
                for p in &weighted.arena_picks {
                    let (all, hero) = (p.counts.unwrap(), p.class_counts.unwrap());
                    eprintln!(
                        "{} 全职业 {:.1}% 猎人 {:.1}%",
                        p.card.name,
                        all.percent(),
                        hero.percent()
                    );
                    assert!(stats.get("MAGE", &p.card).1.is_none());
                }
                assert_eq!(weighted.arena_picks.iter().filter(|p| p.recommended).count(), 1);
            }
            eprintln!(
                "{:?}",
                advice
                    .arena_picks
                    .iter()
                    .map(|p| (&p.card.name, p.recommended))
                    .collect::<Vec<_>>()
            );
            assert!(advice
                .arena_picks
                .iter()
                .any(|p| p.slot == 1 && p.card.id == "WW_001"));
            assert!(advice.arena_picks.iter().all(|p| !p.recommended));
        }
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    #[ignore = "需要竞技场截图与官方卡库"]
    fn draft_screenshot() {
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        set_image();
        let db = CardDb::new(std::path::Path::new("target/release/data"));
        for (center, top, height) in [(1890, 15, 2024), (1895, 15, 2022), (1901, 15, 2026)] {
            let client = WindowRect {
                left: 0,
                top,
                right: center * 2,
                bottom: top + height,
            };
            assert!(has_draft_prompt(client));
            let res = read_candidates(&db, client, "DRUID");
            let result = res.unwrap();
            assert_eq!(
                result.cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
                ["DEEP_029", "END_033", "WORK_050"]
            );
            let mut tr = crate::gamestate::GameTracker::new(vec![]);
            tr.reset_arena_draft("DRUID");
            tr.set_arena_choices("DRUID", result.cards, String::new());
            let advice = crate::ai::arena::evaluate_arena_draft(&tr.snapshot(&db));
            assert_eq!(advice.arena_picks.len(), 3);
            assert!(advice.arena_picks.iter().all(|p| !p.recommended));
            eprintln!(
                "center={center} {:?}",
                advice
                    .arena_picks
                    .iter()
                    .map(|p| p.card.name.as_str())
                    .collect::<Vec<_>>()
            );
        }
        unsafe {
            CoUninitialize();
        }
    }
}
