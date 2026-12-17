pub mod dashboard;
mod icon;
pub mod local_api;
pub mod overlays;
pub mod render;
pub mod tracker;
pub mod tray;

use crate::ai::{self, AiAdvice};
use crate::carddb::{tiles::TileCache, CardDb};
use crate::config::AppConfig;
use crate::config::OverlayConfig;
use crate::gamestate::{GameMode, GameSnapshot, GameTracker};
use crate::logwatch::{self, LogWatcher};
use crate::ocr;
use crate::ui::dashboard::DashboardManager;
use crate::ui::local_api::start_local_api_server;
use crate::ui::overlays::{OverlayDataSource, OverlayKind, OverlayWindow};
use crate::ui::render::{as_pcwstr, to_wide_null, D2dResources};
use crate::ui::tracker::{compute_overlay_layout, find_hearthstone_window, HearthstoneWindow};
use crate::ui::tray::{
    add_tray_icon, register_global_hotkeys, remove_tray_icon, show_tray_menu,
    unregister_global_hotkeys, CMD_DEMO_ARENA, CMD_DEMO_BG, CMD_DEMO_CONSTRUCTED, CMD_EXIT,
    CMD_EXIT_DEMO, CMD_HIDE_LEFT, CMD_HIDE_RIGHT, CMD_OPEN_DASHBOARD, CMD_SETUP_LOG_CONFIG,
    CMD_SYNC_CARDS, CMD_TOGGLE_CLICK_THROUGH, CMD_TOGGLE_DRAFT, CMD_TOGGLE_LEFT,
    CMD_TOGGLE_MULLIGAN, CMD_TOGGLE_OVERLAYS, CMD_TOGGLE_RIGHT, CMD_TRIGGER_OCR, HK_OPEN_DASHBOARD,
    HK_TOGGLE_CLICK_THROUGH, HK_TOGGLE_OVERLAYS, HK_TRIGGER_OCR, WM_APP_LAYOUT, WM_APP_REFRESH,
    WM_APP_TRAY,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, MSG, WM_COMMAND, WM_HOTKEY,
    WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSW,
};

const WM_APP_HOVER: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 4;
const HOST_CLASS_NAME: &str = "HearthLedgerHostMessageClass";

// 统一主控面板状态与原生窗口的显示条件。
fn visible_panels(
    cfg: &OverlayConfig,
    hs: Option<HearthstoneWindow>,
    snap: &GameSnapshot,
    hidden: bool,
) -> [bool; 3] {
    let game_visible =
        hs.is_some_and(|h| !h.is_minimized && (h.is_foreground || cfg.show_in_background));
    if hidden || !cfg.enabled || (!snap.is_demo && !game_visible) || snap.mode == GameMode::Idle {
        return [false; 3];
    }
    let draft = snap.mode == GameMode::ArenaDraft;
    if !snap.is_demo && snap.in_match() && cfg.match_options.disabled_modes.contains(&snap.table.game_type) {
        return [false; 3];
    }
    [
        cfg.show_left && !draft,
        cfg.show_right,
        (cfg.opponent_badges && snap.opponent_slots() > 0)
            || (cfg.show_mulligan && snap.opening_count() > 0)
            || (draft
                && cfg.show_draft_scores
                && (snap.arena_draft.hero_rows.iter().any(|r| r.slot.is_some())
                    || !snap.arena_draft.current_choices.is_empty()
                    || snap.arena_draft.pending_slots.is_some())
                && (cfg.auto_arena || snap.arena_draft.ocr_note != AUTO_DRAFT)),
    ]
}

const AUTO_DRAFT: &str = "自动识别 · 选取率";

fn same_pick(a: &crate::gamestate::ArenaDraftState, b: &crate::gamestate::ArenaDraftState) -> bool {
    a.deck_id == b.deck_id
        && a.hero_class == b.hero_class
        && a.hero_options == b.hero_options
        && a.draft_mode == b.draft_mode
        && a.picked_cards
            .iter()
            .map(|c| &c.id)
            .eq(b.picked_cards.iter().map(|c| &c.id))
        && a.current_choices
            .iter()
            .map(|c| &c.id)
            .eq(b.current_choices.iter().map(|c| &c.id))
        && a.choice_frame == b.choice_frame
        && a.picked_frame == b.picked_frame
        && a.team_preview == b.team_preview
        && a.team_clicks == b.team_clicks
        && a.ocr_note == b.ocr_note
        && a.pending_slots
            .as_ref()
            .map(|slots| slots.each_ref().map(|c| c.as_ref().map(|c| &c.id)))
            == b.pending_slots
                .as_ref()
                .map(|slots| slots.each_ref().map(|c| c.as_ref().map(|c| &c.id)))
}

/// 跨线程共享核心运行态
pub struct SharedRuntime {
    pub config: RwLock<AppConfig>,
    pub card_db: CardDb,
    pub tracker: Mutex<GameTracker>,
    recompute: Mutex<()>,
    pub pick_stats: RwLock<ai::picks::PickStats>,
    hero_stats: RwLock<ai::picks::heroes::HeroStats>,
    hero_history: Mutex<ai::picks::heroes::Personal>,
    sync_heroes: AtomicBool,
    pub sync_picks: AtomicBool,
    forecast: RwLock<
        Option<(
            crate::opponent::forecast::Pool,
            crate::opponent::forecast::Model,
        )>,
    >,
    preview: Mutex<Option<GameSnapshot>>,
    pub snapshot: RwLock<GameSnapshot>,
    pub advice: RwLock<AiAdvice>,
    pub toast: RwLock<String>,
    pub dashboard_log: RwLock<String>,
    pub hs_window: RwLock<Option<HearthstoneWindow>>,
    pub overlays_hidden_manual: AtomicBool,
    pub stop_flag: AtomicBool,
    pub host_hwnd_raw: Arc<AtomicIsize>,
}

impl SharedRuntime {
    pub fn new(cfg: AppConfig, card_db: CardDb) -> Arc<Self> {
        let mut tracker = GameTracker::new(cfg.quests.clone());
        tracker.keep_trade_order = cfg.overlay.match_options.keep_trade_order;
        let snap = tracker.snapshot(&card_db);
        let advice = ai::card_hints(&snap, &Default::default());

        Arc::new(Self {
            pick_stats: RwLock::new(Default::default()),
            hero_stats: RwLock::new(Default::default()),
            hero_history: Mutex::new(ai::picks::heroes::Personal::read(std::path::Path::new(
                &cfg.data_dir,
            ))),
            sync_heroes: AtomicBool::new(false),
            sync_picks: AtomicBool::new(false),
            forecast: RwLock::new(None),
            config: RwLock::new(cfg),
            card_db,
            tracker: Mutex::new(tracker),
            recompute: Mutex::new(()),
            preview: Mutex::new(None),
            snapshot: RwLock::new(snap),
            advice: RwLock::new(advice),
            toast: RwLock::new(String::new()),
            dashboard_log: RwLock::new(String::new()),
            hs_window: RwLock::new(None),
            overlays_hidden_manual: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            host_hwnd_raw: Arc::new(AtomicIsize::new(0)),
        })
    }

    pub fn notify_ui(&self, msg: u32) {
        let raw = self.host_hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn set_preview(&self, scenario: Option<&str>) {
        let preview = scenario.map(|name| {
            let mut tr = GameTracker::new(self.config.read().unwrap().quests.clone());
            logwatch::load_demo_scenario(name, &mut tr, &self.card_db);
            tr.snapshot(&self.card_db)
        });
        *self.preview.lock().unwrap() = preview;
        self.toast.write().unwrap().clear();
        self.recompute_snapshot_and_advice();
    }

    pub fn recompute_snapshot_and_advice(&self) {
        // 选牌、日志、样本更新可同时到达，禁止较早的快照覆盖较新的结果。
        let _guard = self.recompute.lock().unwrap();
        let mut snap = {
            let mut tr = self.tracker.lock().unwrap();
            if tr.quests_dirty {
                tr.quests_dirty = false;
                let quests_copy = tr.quests.clone();
                if let Ok(mut cfg) = self.config.write() {
                    cfg.quests = quests_copy;
                    let _ = cfg.save();
                }
            }
            self.preview
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| tr.snapshot(&self.card_db))
        };
        if snap.mode == GameMode::ArenaDraft && snap.arena_draft.choosing_hero() {
            let cfg = self.config.read().unwrap();
            snap.mode_detail = "竞技场 · 选择英雄".into();
            if cfg.overlay.show_draft_scores {
                snap.arena_draft.hero_rows = self.hero_stats.read().unwrap().rows(
                    cfg.overlay.underground_stats,
                    &snap.arena_draft.hero_options,
                );
                self.hero_history.lock().unwrap().apply(
                    cfg.overlay.underground_stats,
                    &mut snap.arena_draft.hero_rows,
                );
            }
        }
        if !snap.opponent.specified && self.config.read().unwrap().overlay.opponent_forecast {
            if let Some(key) = crate::opponent::forecast::Pool::for_game(&snap) {
                if let Some((_, model)) = self
                    .forecast
                    .read()
                    .unwrap()
                    .as_ref()
                    .filter(|(k, _)| k == &key)
                {
                    snap.opponent.forecast = model.predict(&snap.opponent.originals, &self.card_db);
                } else {
                    snap.opponent.forecast.title = "套牌推测".into();
                    snap.opponent.forecast.detail = "正在读取样本".into();
                }
            }
        }
        let adv = ai::card_hints(&snap, &self.pick_stats.read().unwrap());
        snap.apply_options(&self.config.read().unwrap().overlay.match_options);

        {
            let mut current = self.snapshot.write().unwrap();
            *current = snap;
            *self.advice.write().unwrap() = adv;
        }
        self.notify_ui(WM_APP_REFRESH);
    }

    pub fn snapshot_with_advice(&self) -> (GameSnapshot, AiAdvice) {
        let snapshot = self.snapshot.read().unwrap();
        (snapshot.clone(), self.advice.read().unwrap().clone())
    }

    pub fn push_feedback(&self, toast: impl Into<String>, detail: impl Into<String>) {
        *self.toast.write().unwrap() = toast.into();
        *self.dashboard_log.write().unwrap() = detail.into();
        self.notify_ui(WM_APP_REFRESH);
    }

    fn can_scan(&self) -> bool {
        let cfg = self.config.read().unwrap();
        let ov = &cfg.overlay;
        ov.enabled
            && ov.auto_arena
            && ov.show_draft_scores
            && !self.overlays_hidden_manual.load(Ordering::Relaxed)
    }

    fn scan_heroes(
        &self,
        draft: &crate::gamestate::ArenaDraftState,
        manual: bool,
        window: impl Fn() -> Option<HearthstoneWindow>,
    ) -> Option<usize> {
        let hs = window().filter(|h| h.is_foreground && !h.is_minimized)?;
        let options = ocr::scan_heroes(hs.client);
        let count = options.iter().filter(|s| !s.is_empty()).count();
        if window() != Some(hs) || (!manual && !self.can_scan()) {
            return None;
        }
        {
            let mut tr = self.tracker.lock().unwrap();
            if tr.mode != GameMode::ArenaDraft
                || !same_pick(draft, &tr.arena_draft)
                || self.preview.lock().unwrap().is_some()
            {
                return None;
            }
            if !manual && count <= draft.hero_options.iter().filter(|s| !s.is_empty()).count() {
                return Some(count);
            }
            tr.arena_draft.hero_options = options;
            tr.arena_draft.ocr_note = if manual {
                "手动识别英雄"
            } else {
                AUTO_DRAFT
            }
            .into();
        }
        self.recompute_snapshot_and_advice();
        Some(count)
    }

    // OCR 在独立线程运行，识别期间不占用日志锁。每次提交前复核炉石窗口与本轮选择。
    fn poll_draft(
        &self,
        misses: &mut u8,
        find_hearthstone_window: impl Fn() -> Option<HearthstoneWindow>,
    ) {
        let recommend = self.can_scan();
        let mut draft = {
            let s = self.snapshot.read().unwrap();
            if s.is_demo || s.mode != GameMode::ArenaDraft || s.arena_draft.draft_mode != "DRAFTING"
            {
                return;
            }
            s.arena_draft.clone()
        };
        if draft.hero_class.is_empty() {
            if recommend && draft.choosing_hero() && draft.hero_options.iter().any(String::is_empty)
            {
                self.scan_heroes(&draft, false, find_hearthstone_window);
            }
            return;
        }
        // 套牌核对独立于推荐栏，关掉选取率也要跟踪开局团队。
        let verify = !draft.team_clicks.is_empty() && {
            let cfg = self.config.read().unwrap();
            cfg.overlay.enabled
                && (cfg.overlay.show_right || recommend)
                && !self.overlays_hidden_manual.load(Ordering::Relaxed)
        };
        if !recommend && !verify && draft.choice_frame.is_none() {
            return;
        }
        let Some(hs) = find_hearthstone_window().filter(|h| h.is_foreground && !h.is_minimized)
        else {
            return;
        };
        let client = hs.client;
        let frame = ocr::draft_frame(client);
        if let Some(active) = &draft.choice_frame {
            if !verify
                && frame
                    .as_ref()
                    .is_some_and(|now| active.covered_by_tooltip(now))
                && (draft.current_choices.len() == 3
                    || draft.pending_slots.as_ref().is_some_and(|slots| {
                        slots
                            .iter()
                            .enumerate()
                            .all(|(i, c)| c.is_some() || active.obscured(i))
                    }))
            {
                return;
            }
            if !frame.as_ref().is_some_and(|now| active.matches(now)) {
                // 不等待新一轮 OCR 完成，整组撤下旧卡名、选取率和待补全的槽位。
                let mut tr = self.tracker.lock().unwrap();
                if tr.mode != GameMode::ArenaDraft
                    || !same_pick(&draft, &tr.arena_draft)
                    || self.preview.lock().unwrap().is_some()
                {
                    return;
                }
                tr.arena_draft.clear_offers();
                drop(tr);
                self.recompute_snapshot_and_advice();
                return;
            }
            if !verify && !draft.current_choices.is_empty() {
                return;
            }
        }
        let Some(frame) = frame else {
            return;
        };
        if !verify
            && draft
                .picked_frame
                .as_ref()
                .is_some_and(|old| old.same_picked_offer(&frame))
        {
            // Client chooses 已到达，屏幕上仍是选过的三张牌。
            return;
        }
        let prompt = ocr::draft_prompt(client);
        let team = prompt == Some(ocr::DraftPrompt::Team);
        if verify && prompt == Some(ocr::DraftPrompt::Single) {
            if let Some(cards) = ocr::read_confirmed_team(&self.card_db, client, &draft) {
                if find_hearthstone_window() != Some(hs) || ocr::draft_prompt(client) != prompt {
                    return;
                }
                let mut tr = self.tracker.lock().unwrap();
                if tr.mode != GameMode::ArenaDraft
                    || !same_pick(&draft, &tr.arena_draft)
                    || self.preview.lock().unwrap().is_some()
                {
                    return;
                }
                logwatch::cache_verified_draft(
                    &self.config.read().unwrap().data_dir,
                    &draft,
                    &cards,
                );
                tr.arena_draft.picked_cards = cards;
                tr.arena_draft.team_clicks.clear();
                tr.arena_draft.recompute_curve();
                if tr.arena_draft.team_preview && tr.arena_draft.ocr_note == AUTO_DRAFT {
                    tr.arena_draft.clear_offers();
                }
                tr.arena_draft.team_preview = false;
                draft = tr.arena_draft.clone();
                drop(tr);
                self.recompute_snapshot_and_advice();
            }
        }
        if !recommend {
            return;
        }
        let (choices, pending, corrected, note) = if prompt.is_none() {
            *misses = misses.saturating_add(1);
            if *misses < 2 || draft.ocr_note != AUTO_DRAFT {
                return;
            }
            (Vec::new(), None, None, "")
        } else {
            *misses = 0;
            let changed_stage = team != draft.team_preview;
            if !draft.current_choices.is_empty() && (!changed_stage || draft.ocr_note != AUTO_DRAFT)
            {
                return;
            }
            let (mut slots, _) = match ocr::scan_draft(
                &self.card_db,
                client,
                &draft.hero_class,
                if changed_stage {
                    None
                } else {
                    draft.pending_slots.as_ref()
                },
            ) {
                Ok(r) => r,
                Err(err) => {
                    *self.dashboard_log.write().unwrap() = err;
                    return;
                }
            };
            if find_hearthstone_window() != Some(hs) {
                return;
            }
            for (i, slot) in slots.iter_mut().enumerate() {
                if frame.obscured(i) {
                    *slot = None;
                }
            }
            if !changed_stage
                && draft.pending_slots.as_ref().is_some_and(|prev| {
                    prev.iter()
                        .zip(&slots)
                        .all(|(a, b)| a.is_some() == b.is_some())
                })
            {
                return;
            }
            let corrected = if !team && !verify {
                ocr::visible_count(client)
                    .and_then(|n| ocr::reconcile_visible_deck(&self.card_db, client, &draft, n))
            } else {
                None
            };
            if ocr::draft_prompt(client) != prompt
                || !ocr::draft_frame(client).is_some_and(|now| frame.matches(&now))
            {
                return;
            }
            if slots.iter().all(Option::is_some) {
                (
                    slots.into_iter().flatten().collect(),
                    None,
                    corrected,
                    AUTO_DRAFT,
                )
            } else {
                (Vec::new(), Some(slots), corrected, AUTO_DRAFT)
            }
        };
        if !self.can_scan() || find_hearthstone_window() != Some(hs) {
            return;
        }
        {
            let mut tr = self.tracker.lock().unwrap();
            if tr.mode != GameMode::ArenaDraft
                || !same_pick(&draft, &tr.arena_draft)
                || self.preview.lock().unwrap().is_some()
            {
                return;
            }
            if let Some(cards) = corrected {
                let dir = self.config.read().unwrap().data_dir.clone();
                logwatch::cache_verified_draft(&dir, &draft, &cards);
                tr.arena_draft.picked_cards = cards;
            }
            tr.set_arena_choices(&draft.hero_class, choices, note.into());
            tr.arena_draft.pending_slots = pending.clone();
            if prompt.is_some() {
                tr.arena_draft.team_preview = team;
                tr.arena_draft.choice_frame = Some(frame);
                tr.arena_draft.picked_frame = None;
            }
        }
        *self.dashboard_log.write().unwrap() = if let Some(slots) = pending {
            let missing = slots
                .iter()
                .enumerate()
                .filter(|(_, c)| c.is_none())
                .map(|(i, _)| ["左", "中", "右"][i])
                .collect::<Vec<_>>()
                .join("、");
            format!("{missing}侧卡牌未确认，已识别的卡牌显示选取率")
        } else {
            note.into()
        };
        self.recompute_snapshot_and_advice();
    }

    pub fn trigger_arena_ocr_async(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        rt.push_feedback(
            "请在 10 秒内切回炉石选牌画面",
            "请切回炉石，确保三张候选卡均清晰可见。",
        );

        thread::spawn(move || unsafe {
            for _ in 0..40 {
                if rt.stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                if find_hearthstone_window().is_some_and(|h| h.is_foreground && !h.is_minimized) {
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let llm_cfg = rt.config.read().unwrap().llm.clone();
            let draft = rt.tracker.lock().unwrap().arena_draft.clone();
            if draft.choosing_hero() {
                if let Some(n) = rt.scan_heroes(&draft, true, find_hearthstone_window) {
                    rt.push_feedback(
                        format!("已识别 {n} / 3 个职业"),
                        "右侧列表可查看全部职业的预估选取率和胜率",
                    );
                } else {
                    rt.push_feedback("已跳过英雄识别", "请确认炉石在前台且仍在选择英雄。");
                }
                CoUninitialize();
                return;
            }
            let hero_cls = draft.hero_class.clone();

            let scan = || {
                let hs = find_hearthstone_window()
                    .filter(|w| w.is_foreground && !w.is_minimized)
                    .ok_or("请切回炉石选牌画面")?;
                let frame = ocr::draft_frame(hs.client).ok_or("未读取到选牌画面")?;
                if draft
                    .picked_frame
                    .as_ref()
                    .is_some_and(|old| old.same_picked_offer(&frame))
                {
                    return Err("正在换牌，已忽略上一轮画面".to_string());
                }
                let result = ocr::recognize_arena_choices(&rt.card_db, &llm_cfg, &hero_cls)?;
                if find_hearthstone_window() != Some(hs)
                    || !ocr::draft_frame(hs.client).is_some_and(|now| frame.matches(&now))
                {
                    return Err("选牌画面已变化，已忽略过期结果".to_string());
                }
                Ok((result, frame))
            };
            match scan() {
                Ok((res, frame)) => {
                    let names: Vec<String> = res.cards.iter().map(|c| c.name.clone()).collect();
                    {
                        let mut tr = rt.tracker.lock().unwrap();
                        if !same_pick(&draft, &tr.arena_draft) || tr.mode != GameMode::ArenaDraft {
                            drop(tr);
                            rt.push_feedback(
                                "已跳过过期结果",
                                "竞技场状态已变化，请确认当前选牌。",
                            );
                            CoUninitialize();
                            return;
                        }
                        rt.preview.lock().unwrap().take();
                        tr.set_arena_choices(&hero_cls, res.cards, res.summary_note.clone());
                        tr.arena_draft.choice_frame = Some(frame);
                        tr.arena_draft.picked_frame = None;
                    }
                    rt.recompute_snapshot_and_advice();
                    rt.push_feedback(
                        format!("OCR 识卡成功：{}", names.join(" / ")),
                        format!(
                            "{}\n匹配卡牌：{}\n原始 OCR 文本：{:?}\n{}",
                            res.summary_note,
                            names.join(" | "),
                            res.raw_texts,
                            res.vision_comment
                        ),
                    );
                }
                Err(err) => {
                    rt.push_feedback("竞技场 OCR 识卡未匹配到炉石画面", err);
                }
            }
            CoUninitialize();
        });
    }

    pub fn trigger_sync_cards_async(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        rt.push_feedback(
            "正在同步炉石客户端和国服官网卡库…",
            "正在匹配客户端卡牌编号、官网系列与中文卡图…",
        );

        let configured = rt.config.read().unwrap().hearthstone_install_dir.clone();
        let Some(dir) = crate::carddb::official::directory(&configured) else {
            rt.push_feedback(
                "请先启动炉石或填写安装目录",
                "需要读取客户端的本地卡牌数据表。",
            );
            return;
        };
        thread::spawn(move || match rt.card_db.sync_official(&dir) {
            Ok(st) => {
                rt.tracker.lock().unwrap().refresh_arena_cards(&rt.card_db);
                rt.recompute_snapshot_and_advice();
                rt.push_feedback(
                    format!("卡牌库同步完成（共 {} 张）", st.total_cards),
                    format!(
                        "中文全量卡牌库同步成功！\n总条目：{} 张（可收集 {} 张）\n缓存位置：{}",
                        st.total_cards, st.collectible_cards, st.cache_path
                    ),
                );
            }
            Err(err) => {
                rt.tracker.lock().unwrap().refresh_arena_cards(&rt.card_db);
                rt.recompute_snapshot_and_advice();
                rt.push_feedback("卡牌库同步失败", err);
            }
        });
    }
}

/// UI 主线程拥有的原生 Direct2D 悬浮窗 + 按需 WebView2 主控面板管理器
struct UiController {
    runtime: Arc<SharedRuntime>,
    host_hwnd: HWND,
    overlay_data: Rc<RefCell<OverlayDataSource>>,
    left_overlay: Box<OverlayWindow>,
    right_overlay: Box<OverlayWindow>,
    badges_overlay: Box<OverlayWindow>,
    card_preview: Box<OverlayWindow>,
    hover_target: Option<(String, tracker::WindowRect, std::time::Instant)>,
    last_clock: std::time::Instant,
    dashboard: DashboardManager,
}

struct HostUserData {
    ptr: *mut UiController,
}

fn hand_key(id: &str) -> Option<(i32, &str)> {
    let (eid, cid) = id.strip_prefix("hand:")?.split_once(':')?;
    Some((eid.parse().ok()?, cid))
}

impl UiController {
    fn clear_hover(&mut self) {
        self.card_preview.set_visible(false);
        let linked = self
            .overlay_data
            .borrow_mut()
            .hovered
            .take()
            .is_some_and(|v| v.impact.is_some());
        if linked {
            self.right_overlay.request_repaint();
        }
    }
    fn sync_data_and_repaint(&mut self) {
        let (snap, adv) = self.runtime.snapshot_with_advice();
        let cfg = self.runtime.config.read().unwrap().clone();

        {
            let mut ds = self.overlay_data.borrow_mut();
            if let Some((id, _, _)) = &self.hover_target {
                // 保持鼠标不动时，手牌、费用或场面变化也需要重算关联。
                if let Some((eid, cid)) = hand_key(id) {
                    if let Some(view) = ds.hovered.as_ref() {
                        if !snap.my_hand.iter().any(|c| c.id == eid && c.card_id == cid)
                            || self.runtime.card_db.impact(&snap, eid).as_ref()
                                != view.impact.as_deref()
                        {
                            ds.hovered = None;
                            self.card_preview.set_visible(false);
                        }
                    }
                }
            }
            ds.snapshot = snap;
            ds.advice = adv;
            ds.click_through = cfg.overlay.click_through;
        }

        self.apply_layout_and_style();
        self.left_overlay.request_repaint();
        self.right_overlay.request_repaint();
        self.badges_overlay.request_repaint();
        self.card_preview.request_repaint();
    }

    fn apply_layout_and_style(&mut self) {
        let cfg = self.runtime.config.read().unwrap().clone();
        let hs = *self.runtime.hs_window.read().unwrap();
        let snap = self.runtime.snapshot.read().unwrap();
        let snap_mode = snap.mode;
        let choosing_hero = snap.arena_draft.choosing_hero();
        let [left, right, badges] = visible_panels(
            &cfg.overlay,
            hs,
            &snap,
            self.runtime.overlays_hidden_manual.load(Ordering::Relaxed),
        );
        let dock_draft = !snap.is_demo;
        let opening = snap.opening_count();
        let slots = snap.opponent_slots();
        self.left_overlay.panel.prepare(&snap);
        self.right_overlay.panel.prepare(&snap);
        let left_h = self.left_overlay.panel.ideal_height(&snap, true);
        let right_h = self.right_overlay.panel.ideal_height(&snap, false);
        drop(snap);
        let mut layout = compute_overlay_layout(
            hs,
            cfg.overlay.auto_dock,
            cfg.overlay.left_width,
            cfg.overlay.right_width,
            if opening > 0 { 48 } else { 39 },
            cfg.overlay.ui_scale,
        );

        let mut badges_scale = layout.scale;
        if opening > 0 {
            if let Some(h) = hs {
                (layout.badges, badges_scale) = tracker::opening_layout(h.client, opening);
            }
        } else if slots > 0 {
            if let Some(h) = hs {
                (layout.badges, badges_scale) = tracker::opponent_layout(h.client, slots);
            }
        } else if snap_mode == GameMode::ArenaDraft {
            if let Some(h) = hs.filter(|_| dock_draft) {
                let c = h.client;
                let height = c.height() as f32;
                let center = c.left + c.width() / 2 - (height * 0.158) as i32;
                let half = (height * 0.387) as i32;
                badges_scale = (height / 1100.).clamp(0.85, 2.8);
                let y = if choosing_hero { 0.641 } else { 0.542 };
                let top = c.top + (height * y) as i32;
                layout.badges = tracker::WindowRect {
                    left: center - half,
                    right: center + half,
                    top,
                    bottom: top + (badges_scale * 39.) as i32,
                };
            }
        }
        if matches!(
            snap_mode,
            GameMode::Constructed | GameMode::ArenaMatch | GameMode::ArenaDraft
        ) {
            for (rect, content) in [(&mut layout.left, left_h), (&mut layout.right, right_h)] {
                rect.bottom = rect
                    .bottom
                    .min(rect.top + (content * layout.scale).ceil() as i32);
            }
        }
        self.badges_overlay.set_opacity(cfg.overlay.opacity);
        self.badges_overlay.set_click_through(
            opening > 0 || slots > 0 || choosing_hero || cfg.overlay.click_through,
        );
        for ov in [&mut self.left_overlay, &mut self.right_overlay] {
            ov.set_opacity(cfg.overlay.opacity);
            ov.set_click_through(cfg.overlay.click_through);
        }

        self.left_overlay
            .set_bounds(layout.left, layout.scale, left);
        self.right_overlay
            .set_bounds(layout.right, layout.scale, right);
        self.badges_overlay
            .set_bounds(layout.badges, badges_scale, badges);
        self.follow_game();
    }

    fn follow_game(&self) {
        if self.overlay_data.borrow().snapshot.is_demo {
            return;
        }
        if let Some(hs) = *self.runtime.hs_window.read().unwrap() {
            OverlayWindow::follow_game(
                hs.handle,
                [
                    &self.left_overlay,
                    &self.right_overlay,
                    &self.badges_overlay,
                    &self.card_preview,
                ],
            );
        }
    }

    fn update_hover(&mut self) {
        let mut p = windows::Win32::Foundation::POINT::default();
        let enabled = self.runtime.config.read().unwrap().overlay.hover_preview
            && (self.overlay_data.borrow().snapshot.is_demo
                || self
                    .runtime
                    .hs_window
                    .read()
                    .unwrap()
                    .is_some_and(|hs| hs.is_foreground && !hs.is_minimized));
        // 按住 Shift 时允许从源卡移入候选窗口，不因跨过缝隙或其他卡行而切换。
        let locked = enabled
            && self
                .overlay_data
                .borrow()
                .hovered
                .as_ref()
                .is_some_and(|v| v.can_scroll())
            && overlays::shift_pressed()
            && self.hover_target.as_ref().is_some_and(|(id, row, _)| {
                [
                    &self.badges_overlay,
                    &self.right_overlay,
                    &self.left_overlay,
                ]
                .into_iter()
                .any(|ov| {
                    ov.hovered_card((row.left + row.right) / 2, (row.top + row.bottom) / 2)
                        .is_some_and(|(cur, r)| cur == id && r == *row)
                })
            });
        self.card_preview.set_click_through(!locked);
        if locked {
            return;
        }
        let hit = if enabled
            && unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_ok()
        {
            [
                &self.badges_overlay,
                &self.right_overlay,
                &self.left_overlay,
            ]
            .into_iter()
            .find_map(|ov| ov.hovered_card(p.x, p.y))
        } else {
            None
        };
        let Some((id, row)) = hit else {
            if self.hover_target.take().is_some() {
                self.clear_hover();
            }
            return;
        };
        match &self.hover_target {
            Some((old, r, since)) if old == id && *r == row => {
                if since.elapsed() < Duration::from_millis(110)
                    || self.overlay_data.borrow().hovered.is_some()
                {
                    return;
                }
            }
            _ => {
                self.hover_target = Some((id.into(), row, std::time::Instant::now()));
                self.clear_hover();
                return;
            }
        }
        let snap = self.runtime.snapshot.read().unwrap();
        let db = &self.runtime.card_db;
        let mut preview = if let Some((eid, cid)) = hand_key(id) {
            let Some(card) = db.get_by_id(cid) else {
                return;
            };
            if !snap.my_hand.iter().any(|e| e.id == eid && e.card_id == cid) {
                return;
            }
            let mut view = db.card_preview(card, &snap.my_class, snap.mode == GameMode::ArenaMatch);
            view.impact = db.impact(&snap, eid).map(Rc::new);
            view
        } else if let Some(key) = id.strip_prefix("board:") {
            let left = key.starts_with("true:");
            let Some(r) = snap.field(left).iter().find(|r| r.hover_id(left) == id) else { return };
            let class = if left { &snap.opp_class } else { &snap.my_class };
            let mut view = if r.kind == "附加" {
                crate::carddb::preview::CardPreview::default()
            } else { db.get_by_id(&r.card.card_id)
                .map(|c| db.card_preview(c, class, snap.mode == GameMode::ArenaMatch))
                .unwrap_or_default() };
            view.heading = format!("{} · {}", if left { "对手" } else { "我方" }, r.kind);
            let mut details = Vec::new();
            if r.turn > 0 { details.push(format!("第 {} 回合入场", r.turn)); }
            if r.sequence > 0 { details.push(format!("在场顺序 {}", r.sequence)); }
            if r.position > 0 { details.push(format!("位置 {}", r.position)); }
            if !r.status.is_empty() { details.push(r.status.clone()); }
            view.effects.insert(0, (format!("{}  {}", r.card.name, r.stat), details.join(" · ")));
            view
        } else if let Some(key) = id.strip_prefix("insert:") {
            let left = key.starts_with("true:");
            let active = key.split(':').nth(1) == Some("true");
            let report = snap.inserts(left);
            let items = if active { &report.active } else { &report.history };
            let Some(item) = items.iter().find(|r| r.hover_id(left, active) == id) else { return };
            let class = if left { &snap.opp_class } else { &snap.my_class };
            let mut view = db.get_by_id(&item.card.card_id)
                .map(|card| db.card_preview(card, class, snap.mode == GameMode::ArenaMatch))
                .unwrap_or_default();
            view.heading = if active { "牌库记录" } else { "其他去向" }.into();
            let mut title = item.card.name.clone();
            if item.turn > 0 {
                let when = if item.card.total > 1 { "最近" } else { "" };
                title.push_str(&format!(" · {when}第 {} 回合", item.turn));
            }
            view.effects.insert(0, (title, item.detail(active)));
            view
        } else if let Some(key) = id.strip_prefix("order:") {
            let Some((eid, cid)) = key.split_once(':') else {
                return;
            };
            let Some(p) = snap
                .deck_order
                .iter()
                .find(|p| Some(p.entity) == eid.parse().ok() && p.card.card_id == cid)
            else {
                return;
            };
            let Some(card) = db.get_by_id(cid) else {
                return;
            };
            let mut view = db.card_preview(card, &snap.my_class, snap.mode == GameMode::ArenaMatch);
            let detail = if p.label == "库底" {
                "已知在牌库底部，列表不表示库底牌的先后顺序。"
            } else {
                "按从牌库顶正常抽牌计算。定向检索、从库底抽牌和洗牌可能改变结果。"
            };
            view.effects
                .insert(0, (format!("{} · {}", p.label, p.source), detail.into()));
            view
        } else if let Some(key) = id.strip_prefix("counter:") {
            let Some((side, idx)) = key.split_once(':') else {
                return;
            };
            let Ok(slot) = idx.parse::<usize>() else {
                return;
            };
            crate::carddb::preview::CardPreview::counter(side == "left", slot)
        } else if id.starts_with("opp:") {
            let Some(hand) = snap.opp_hand.iter().find(|h| h.hover_id() == id) else {
                return;
            };
            db.opponent_preview(
                hand,
                &snap.opp_class,
                snap.mode == GameMode::ArenaMatch,
                &snap.opponent.format,
            )
        } else if let Some(key) = id.strip_prefix("secret:") {
            let Some(view) = snap
                .opp_secrets
                .iter()
                .find(|s| key == format!("{}:{}", s.entity_id, s.possible_names.len()))
                .and_then(|s| db.secret_preview(s))
            else {
                return;
            };
            view
        } else {
            let Some(card) = db.get_by_id(id) else {
                return;
            };
            let hero = if snap.mode == GameMode::ArenaDraft {
                &snap.arena_draft.hero_class
            } else if self.left_overlay.hovered_card(p.x, p.y).is_some() {
                &snap.opp_class
            } else {
                &snap.my_class
            };
            db.card_preview(
                card,
                hero,
                matches!(snap.mode, GameMode::ArenaDraft | GameMode::ArenaMatch),
            )
        };
        if snap.mode == GameMode::ArenaDraft && self.badges_overlay.hovered_card(p.x, p.y).is_some()
        {
            if let Some(score) = self
                .runtime
                .advice
                .read()
                .unwrap()
                .arena_picks
                .iter()
                .find(|s| s.card.id == id)
            {
                let heading = "选取率 · 选中 / 出现".to_string();
                let desc = score.detail();
                preview.effects.insert(0, (heading, desc));
            }
        }
        drop(snap);
        let dip_w = preview.width();
        let dip_h = preview.height();
        let linked = preview.impact.is_some();
        self.overlay_data.borrow_mut().hovered = Some(preview);
        if linked {
            self.right_overlay.request_repaint();
        }
        let work = tracker::monitor_work_area(row);
        let room = (row.left - work.left).max(work.right - row.right);
        let scale = tracker::compute_adaptive_scale(work, 1.)
            .min((work.height() - 14) as f32 / dip_h)
            .min((room as f32) / (dip_w + 22.))
            .max(0.85);
        let width = (dip_w * scale).round() as i32;
        let height = (dip_h * scale).round() as i32;
        let gap = (16. * scale) as i32;
        let left = if row.left - work.left >= width + gap {
            row.left - width - gap
        } else if work.right - row.right >= width + gap {
            row.right + gap
        } else {
            (p.x - width - gap)
                .max(work.left)
                .min((work.right - width).max(work.left))
        };
        let top = ((row.top + row.bottom - height) / 2)
            .clamp(work.top + 5, (work.bottom - height - 5).max(work.top + 5));
        self.card_preview.set_bounds(
            tracker::WindowRect {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            scale,
            true,
        );
        self.card_preview.request_repaint();
    }

    fn toggle_overlays(&mut self) {
        let prev = self
            .runtime
            .overlays_hidden_manual
            .fetch_xor(true, Ordering::Relaxed);
        let now_visible = prev;
        self.runtime.push_feedback(
            if now_visible {
                "已显示所有置顶悬浮窗"
            } else {
                "已隐藏所有悬浮窗（按 Ctrl+Shift+H 恢复）"
            },
            if now_visible {
                "悬浮窗已恢复显示。"
            } else {
                "悬浮窗已临时隐藏，可通过托盘图标或 Ctrl+Shift+H 重新呼出。"
            },
        );
        self.apply_layout_and_style();
    }

    fn toggle_click_through(&mut self) {
        let enabled = {
            let mut cfg = self.runtime.config.write().unwrap();
            cfg.overlay.click_through = !cfg.overlay.click_through;
            let _ = cfg.save();
            cfg.overlay.click_through
        };
        self.runtime.push_feedback(
            if enabled {
                "已开启鼠标穿透（点击将直达游戏画面）"
            } else {
                "已关闭鼠标穿透（可拖动悬浮窗顶栏）"
            },
            if enabled {
                "鼠标穿透已开启：悬浮窗完全不阻挡游戏点击操作。"
            } else {
                "鼠标穿透已关闭：可拖动悬浮窗顶部标题栏调整位置。"
            },
        );
        self.sync_data_and_repaint();
    }

    fn run_setup_log_config(&mut self) {
        let custom_path = self.runtime.config.read().unwrap().log_config_path.clone();
        match logwatch::ensure_log_config(&custom_path) {
            Ok(msg) => self.runtime.push_feedback("炉石 log.config 配置成功", msg),
            Err(err) => self.runtime.push_feedback("炉石日志配置失败", err),
        }
    }

    fn change_panel(&mut self, cmd: u32) {
        let mut cfg = self.runtime.config.write().unwrap();
        let panel = match cmd {
            CMD_TOGGLE_LEFT | CMD_HIDE_LEFT => &mut cfg.overlay.show_left,
            CMD_TOGGLE_RIGHT | CMD_HIDE_RIGHT => &mut cfg.overlay.show_right,
            CMD_TOGGLE_MULLIGAN => &mut cfg.overlay.show_mulligan,
            _ => &mut cfg.overlay.show_draft_scores,
        };
        *panel = !*panel
            && matches!(
                cmd,
                CMD_TOGGLE_LEFT | CMD_TOGGLE_RIGHT | CMD_TOGGLE_DRAFT | CMD_TOGGLE_MULLIGAN
            );
        let saved = cfg.save();
        drop(cfg);
        if let Err(e) = saved {
            self.runtime.push_feedback("窗口设置未保存", e);
        }
        if cmd == CMD_TOGGLE_DRAFT {
            self.runtime.recompute_snapshot_and_advice();
        }
        self.apply_layout_and_style();
    }

    fn handle_command_id(&mut self, cmd: u32) {
        match cmd {
            CMD_OPEN_DASHBOARD => self.dashboard.open(),
            CMD_TOGGLE_OVERLAYS => self.toggle_overlays(),
            CMD_TOGGLE_CLICK_THROUGH => self.toggle_click_through(),
            CMD_TRIGGER_OCR => self.runtime.trigger_arena_ocr_async(),
            CMD_TOGGLE_LEFT | CMD_TOGGLE_RIGHT | CMD_TOGGLE_DRAFT | CMD_HIDE_LEFT
            | CMD_HIDE_RIGHT | CMD_TOGGLE_MULLIGAN => self.change_panel(cmd),
            CMD_DEMO_CONSTRUCTED => self.runtime.set_preview(Some("constructed")),
            CMD_DEMO_ARENA => self.runtime.set_preview(Some("arena_draft")),
            CMD_DEMO_BG => self.runtime.set_preview(Some("battlegrounds")),
            CMD_EXIT_DEMO => self.runtime.set_preview(None),
            CMD_SETUP_LOG_CONFIG => self.run_setup_log_config(),
            CMD_SYNC_CARDS => self.runtime.trigger_sync_cards_async(),
            CMD_EXIT => {
                self.runtime.stop_flag.store(true, Ordering::Relaxed);
                self.dashboard.close_if_open();
                unsafe {
                    PostQuitMessage(0);
                }
            }
            _ => {}
        }
    }
}

/// 启动原生 Windows 桌面应用主循环（Direct2D 高分屏自适应三悬浮窗 + 托盘 + 现代暗黑按需主控面板）
pub fn run_native_app(cfg: AppConfig, card_db: CardDb) -> Result<(), String> {
    unsafe {
        // 重复启动只唤回已有面板，避免多套悬浮窗叠放、快捷键被旧实例占用。
        let cls = to_wide_null(HOST_CLASS_NAME);
        if let Ok(host) = FindWindowW(as_pcwstr(&cls), PCWSTR::null()) {
            if PostMessageW(
                host,
                WM_COMMAND,
                WPARAM(CMD_OPEN_DASHBOARD as usize),
                LPARAM(0),
            )
            .is_ok()
            {
                return Ok(());
            }
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| format!("初始化 Windows COM 线程失败: {}", e))?;
    }

    OverlayWindow::register_class()?;
    DashboardManager::register_class()?;
    register_host_class()?;

    let d2d_res = Rc::new(D2dResources::new()?);
    let runtime = SharedRuntime::new(cfg.clone(), card_db);
    let api_port = start_local_api_server(Arc::clone(&runtime))?;

    let tiles = Arc::new(TileCache::new(
        std::path::Path::new(&cfg.data_dir),
        runtime.card_db.images.clone(),
    ));
    let overlay_data = Rc::new(RefCell::new(OverlayDataSource {
        snapshot: runtime.snapshot.read().unwrap().clone(),
        advice: runtime.advice.read().unwrap().clone(),
        click_through: cfg.overlay.click_through,
        hovered: None,
    }));

    let layout = compute_overlay_layout(
        find_hearthstone_window(),
        cfg.overlay.auto_dock,
        cfg.overlay.left_width,
        cfg.overlay.right_width,
        39,
        cfg.overlay.ui_scale,
    );

    let left_overlay = OverlayWindow::create(
        OverlayKind::Left,
        "HearthLedger 左侧记牌与情报悬浮窗",
        layout.left,
        layout.scale,
        cfg.overlay.opacity,
        cfg.overlay.click_through,
        Rc::clone(&d2d_res),
        Rc::clone(&overlay_data),
        tiles.clone(),
        runtime.host_hwnd_raw.clone(),
    )?;
    let right_overlay = OverlayWindow::create(
        OverlayKind::Right,
        "HearthLedger 右侧牌库与任务悬浮窗",
        layout.right,
        layout.scale,
        cfg.overlay.opacity,
        cfg.overlay.click_through,
        Rc::clone(&d2d_res),
        Rc::clone(&overlay_data),
        tiles.clone(),
        runtime.host_hwnd_raw.clone(),
    )?;
    let badges_overlay = OverlayWindow::create(
        OverlayKind::Badges,
        "HearthLedger 起手留换与选牌提示",
        layout.badges,
        layout.scale,
        cfg.overlay.opacity,
        cfg.overlay.click_through,
        Rc::clone(&d2d_res),
        Rc::clone(&overlay_data),
        tiles.clone(),
        runtime.host_hwnd_raw.clone(),
    )?;

    let card_preview = OverlayWindow::create(
        OverlayKind::Preview,
        "HearthLedger 卡牌详情",
        layout.right,
        layout.scale,
        1.,
        true,
        d2d_res.clone(),
        overlay_data.clone(),
        Arc::new(TileCache::portraits(
            std::path::Path::new(&cfg.data_dir),
            runtime.card_db.images.clone(),
        )),
        runtime.host_hwnd_raw.clone(),
    )?;
    let dashboard = DashboardManager::new(api_port, &cfg.data_dir);

    let mut controller = Box::new(UiController {
        runtime: Arc::clone(&runtime),
        host_hwnd: HWND::default(),
        overlay_data,
        left_overlay,
        right_overlay,
        badges_overlay,
        card_preview,
        hover_target: None,
        last_clock: std::time::Instant::now(),
        dashboard,
    });

    let host_hwnd = create_host_window(&mut *controller)?;
    controller.host_hwnd = host_hwnd;
    runtime
        .host_hwnd_raw
        .store(host_hwnd.0 as isize, Ordering::Relaxed);

    add_tray_icon(host_hwnd)?;
    register_global_hotkeys(host_hwnd);

    controller.sync_data_and_repaint();
    if !std::env::args().any(|arg| arg == "--tray") {
        controller.dashboard.open();
    }

    // 启动轻量后台日志监听 + 炉石窗口追踪线程
    let bg_rt = Arc::clone(&runtime);
    let bg_handle = thread::spawn(move || {
        let mut watcher = LogWatcher::new();
        let mut last_hs: Option<HearthstoneWindow> = None;
        while !bg_rt.stop_flag.load(Ordering::Relaxed) {
            let cfg_snap = bg_rt.config.read().unwrap().clone();
            let hs_now = find_hearthstone_window();
            if last_hs.is_none() && hs_now.is_some() {
                if let Some(dir) =
                    crate::carddb::official::directory(&cfg_snap.hearthstone_install_dir)
                {
                    bg_rt.card_db.load_installed_if_empty(&dir);
                    if bg_rt.card_db.needs_sync(&dir) {
                        bg_rt.trigger_sync_cards_async();
                    }
                }
            }
            let log_changed = if hs_now.is_some() {
                let mut tr = bg_rt.tracker.lock().unwrap();
                let before = &tr.arena_draft;
                let offer = (tr.mode == GameMode::ArenaDraft
                    && before.choosing_hero()
                    && !before.deck_id.is_empty()
                    && before.hero_options.iter().all(|s| !s.is_empty()))
                .then(|| (before.deck_id.clone(), before.hero_options.clone()));
                let changed = watcher.poll(&cfg_snap, &mut tr, &bg_rt.card_db);
                if let Some((id, options)) = offer.filter(|_| changed) {
                    let after = &tr.arena_draft;
                    if after.deck_id == id && !after.hero_class.is_empty() {
                        let class = after.hero_class.clone();
                        drop(tr);
                        let mut history = bg_rt.hero_history.lock().unwrap();
                        if history.record(cfg_snap.overlay.underground_stats, &options, &class) {
                            if let Err(e) = history.save(std::path::Path::new(&cfg_snap.data_dir)) {
                                *bg_rt.dashboard_log.write().unwrap() =
                                    format!("个人英雄选取率保存失败 {e}");
                            }
                        }
                    }
                }
                changed
            } else if last_hs.is_some() {
                watcher = LogWatcher::new();
                bg_rt.tracker.lock().unwrap().leave_game();
                true
            } else {
                false
            };
            if hs_now != last_hs {
                last_hs = hs_now;
                *bg_rt.hs_window.write().unwrap() = hs_now;
                bg_rt.notify_ui(WM_APP_LAYOUT);
            }
            if log_changed {
                bg_rt.preview.lock().unwrap().take();
                bg_rt.toast.write().unwrap().clear();
                bg_rt.recompute_snapshot_and_advice();
            }

            for _ in 0..3 {
                thread::sleep(Duration::from_millis(50));
                bg_rt.notify_ui(WM_APP_HOVER);
            }
        }
    });

    // 网络请求在独立线程运行。只用预设模式和职业拼接公开统计地址。
    let model_rt = Arc::clone(&runtime);
    thread::spawn(move || {
        use crate::opponent::forecast::Pool;
        let mut last = None;
        let mut next = std::time::Instant::now();
        while !model_rt.stop_flag.load(Ordering::Relaxed) {
            let (enabled, dir) = {
                let cfg = model_rt.config.read().unwrap();
                (cfg.overlay.opponent_forecast, cfg.data_dir.clone())
            };
            let key = if enabled {
                Pool::for_game(&model_rt.snapshot.read().unwrap())
            } else {
                None
            };
            if key != last || (key.is_some() && std::time::Instant::now() >= next) {
                if matches!(key, Some(Pool::Arena(..))) && last.is_none() {
                    let cfg = model_rt.config.read().unwrap().clone();
                    logwatch::learn_arena_teams(&cfg, &model_rt.card_db);
                }
                let model = key.as_ref().map(|k| {
                    (
                        k.clone(),
                        k.load(std::path::Path::new(&dir), &model_rt.card_db),
                    )
                });
                *model_rt.forecast.write().unwrap() = model;
                last = key;
                next = std::time::Instant::now() + Duration::from_secs(1800);
                model_rt.recompute_snapshot_and_advice();
            }
            thread::sleep(Duration::from_millis(950));
        }
    });
    // 选英雄通常只有几秒。提前准备职业表，慢请求不阻塞单卡推荐和 OCR。
    let hero_rt = Arc::clone(&runtime);
    thread::spawn(move || {
        let mut last = None;
        let mut next = std::time::Instant::now();
        while !hero_rt.stop_flag.load(Ordering::Relaxed) {
            let (dir, mode, enabled) = {
                let cfg = hero_rt.config.read().unwrap();
                (
                    cfg.data_dir.clone(),
                    cfg.overlay.underground_stats,
                    cfg.overlay.show_draft_scores,
                )
            };
            let force = hero_rt.sync_heroes.swap(false, Ordering::Relaxed);
            if force || (enabled && (last != Some(mode) || std::time::Instant::now() >= next)) {
                let stats =
                    ai::picks::heroes::HeroStats::fetch(std::path::Path::new(&dir), mode, force);
                if hero_rt.config.read().unwrap().overlay.underground_stats == mode {
                    *hero_rt.hero_stats.write().unwrap() = stats;
                    hero_rt.recompute_snapshot_and_advice();
                    last = Some(mode);
                    next = std::time::Instant::now() + Duration::from_secs(1800);
                }
            }
            thread::sleep(Duration::from_millis(900));
        }
    });
    let picks_rt = Arc::clone(&runtime);
    thread::spawn(move || {
        let mut last = None;
        let mut next = std::time::Instant::now();
        while !picks_rt.stop_flag.load(Ordering::Relaxed) {
            let (dir, mode) = {
                let cfg = picks_rt.config.read().unwrap();
                (cfg.data_dir.clone(), cfg.overlay.underground_stats)
            };
            let hero = picks_rt
                .snapshot
                .read()
                .unwrap()
                .arena_draft
                .hero_class
                .clone();
            let key = (mode, hero);
            let force = picks_rt.sync_picks.swap(false, Ordering::Relaxed);
            if last.as_ref() != Some(&key) || force || std::time::Instant::now() >= next {
                let stats = ai::picks::PickStats::fetch(&dir, mode, &key.1, force);
                if picks_rt.config.read().unwrap().overlay.underground_stats == mode
                    && !picks_rt.stop_flag.load(Ordering::Relaxed)
                {
                    *picks_rt.pick_stats.write().unwrap() = stats;
                    picks_rt.recompute_snapshot_and_advice();
                    last = Some(key);
                    next = std::time::Instant::now() + Duration::from_secs(1800);
                }
            }
            thread::sleep(Duration::from_millis(900));
        }
    });

    let ocr_rt = Arc::clone(&runtime);
    let ocr_handle = thread::spawn(move || {
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
            return;
        }
        let mut misses = 0;
        while !ocr_rt.stop_flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(180));
            ocr_rt.poll_draft(&mut misses, find_hearthstone_window);
        }
        unsafe {
            CoUninitialize();
        }
    });
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    runtime.stop_flag.store(true, Ordering::Relaxed);
    runtime.host_hwnd_raw.store(0, Ordering::Relaxed);
    unregister_global_hotkeys(host_hwnd);
    remove_tray_icon(host_hwnd);
    unsafe {
        let _ = DestroyWindow(host_hwnd);
        CoUninitialize();
    }
    let _ = bg_handle.join();
    let _ = ocr_handle.join();
    Ok(())
}

fn register_host_class() -> Result<(), String> {
    unsafe {
        let hinst =
            GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
        let cls = to_wide_null(HOST_CLASS_NAME);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(host_wnd_proc),
            hIcon: icon::load(false)?,
            hInstance: hinst.into(),
            lpszClassName: as_pcwstr(&cls),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        Ok(())
    }
}

fn create_host_window(controller: *mut UiController) -> Result<HWND, String> {
    unsafe {
        let hinst =
            GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
        let cls = to_wide_null(HOST_CLASS_NAME);
        let title = to_wide_null("HearthLedgerHost");
        let ud = Box::into_raw(Box::new(HostUserData { ptr: controller }));
        CreateWindowExW(
            Default::default(),
            as_pcwstr(&cls),
            as_pcwstr(&title),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinst,
            Some(ud as *const _),
        )
        .map_err(|e| format!("创建隐藏消息宿主窗口失败: {}", e))
    }
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA, WM_NCCREATE,
        WM_NCDESTROY,
    };

    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(1);
    }

    let ud_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostUserData;
    if ud_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctrl = &mut *(*ud_ptr).ptr;

    match msg {
        overlays::WM_PREVIEW_SCROLL => {
            let mut ds = ctrl.overlay_data.borrow_mut();
            if let Some(view) = ds.hovered.as_mut() {
                view.scroll(lparam.0 as i32);
                drop(ds);
                ctrl.card_preview.request_repaint();
            }
            LRESULT(0)
        }
        WM_APP_HOVER => {
            if ctrl.last_clock.elapsed() >= Duration::from_secs(1) {
                ctrl.last_clock = std::time::Instant::now();
                let ds = ctrl.overlay_data.borrow();
                if ds.snapshot.in_match() && !ds.snapshot.is_demo && ds.snapshot.table.options.timer {
                    drop(ds);
                    ctrl.left_overlay.request_repaint();
                    ctrl.right_overlay.request_repaint();
                }
            }
            ctrl.update_hover();
            ctrl.follow_game();
            LRESULT(0)
        }
        WM_APP_REFRESH => {
            ctrl.sync_data_and_repaint();
            LRESULT(0)
        }
        WM_APP_LAYOUT => {
            ctrl.apply_layout_and_style();
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                let ov_vis = !ctrl.runtime.overlays_hidden_manual.load(Ordering::Relaxed);
                let ov = ctrl.runtime.config.read().unwrap().overlay.clone();
                let demo = ctrl.runtime.snapshot.read().unwrap().is_demo;
                show_tray_menu(
                    hwnd,
                    ov_vis,
                    ov.click_through,
                    ov.show_left,
                    ov.show_right,
                    ov.show_draft_scores,
                    ov.show_mulligan,
                    demo,
                );
            } else if ev == WM_LBUTTONDBLCLK {
                ctrl.dashboard.open();
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            match wparam.0 as i32 {
                HK_TOGGLE_OVERLAYS => ctrl.toggle_overlays(),
                HK_TOGGLE_CLICK_THROUGH => ctrl.toggle_click_through(),
                HK_TRIGGER_OCR => ctrl.runtime.trigger_arena_ocr_async(),
                HK_OPEN_DASHBOARD => ctrl.dashboard.open(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 & 0xFFFF) as u32;
            ctrl.handle_command_id(cmd);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(ud_ptr);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_choices_end_with_log_confirmation_and_cannot_enter_the_deck() {
        use crate::parser::arena::parse_arena_log_line;
        let rt = SharedRuntime::new(
            AppConfig::default_with_data_dir("target/test-fixtures"),
            CardDb::new(std::path::Path::new("target/test-fixtures")),
        );
        let log = |s| parse_arena_log_line(s, &mut rt.tracker.lock().unwrap(), &rt.card_db);
        assert!(log(
            "DraftManager.OnBegin - Got new draft deck with ID: 123"
        ));
        assert!(log("SetDraftMode - DRAFTING"));
        rt.recompute_snapshot_and_advice();
        let start = rt.snapshot.read().unwrap().arena_draft.clone();
        assert!(start.choosing_hero());
        assert_eq!(start.hero_rows.len(), 11);
        rt.tracker.lock().unwrap().arena_draft.hero_options =
            ["MAGE", "HUNTER", "DRUID"].map(String::from);
        rt.recompute_snapshot_and_advice();
        let (s, adv) = rt.snapshot_with_advice();
        assert_eq!(adv.steps.len(), 3);
        assert!(adv.arena_picks.is_empty());
        assert!(!same_pick(&start, &s.arena_draft));
        assert!(log("Client chooses: 雷克萨 (HERO_05)"));
        assert!(log("DraftManager.OnChosen(): hero=HERO_05"));
        rt.recompute_snapshot_and_advice();
        let d = rt.snapshot.read().unwrap().arena_draft.clone();
        assert!(!same_pick(&s.arena_draft, &d));
        assert_eq!(d.hero_class, "HUNTER");
        assert_eq!(d.deck_id, "123");
        assert!(d.hero_rows.is_empty() && d.hero_options.iter().all(String::is_empty));
        assert!(d.picked_cards.is_empty());
        assert_eq!(d.pick_number, 1);
        let card = rt.card_db.get_by_id("CS2_029").unwrap();
        rt.tracker
            .lock()
            .unwrap()
            .set_arena_choices("HUNTER", vec![card; 3], AUTO_DRAFT.into());
        rt.recompute_snapshot_and_advice();
        assert_eq!(rt.advice.read().unwrap().arena_picks.len(), 3);
    }

    #[test]
    fn preview_does_not_replace_live_deck() {
        let rt = SharedRuntime::new(
            AppConfig::default_with_data_dir(""),
            CardDb::new(std::path::Path::new("target/test-fixtures")),
        );
        assert_eq!(rt.snapshot.read().unwrap().mode, GameMode::Idle);
        assert!(!rt.snapshot.read().unwrap().is_demo);
        {
            let mut tr = rt.tracker.lock().unwrap();
            tr.reset_arena_draft("DRUID");
            tr.pick_arena_card(rt.card_db.get_by_id("CS2_029").unwrap());
        }
        rt.set_preview(Some("constructed"));
        assert!(rt.snapshot.read().unwrap().is_demo);
        rt.set_preview(None);
        let snap = rt.snapshot.read().unwrap();
        assert_eq!(snap.my_class, "DRUID");
        assert_eq!(snap.my_deck_count, 1);
        assert!(!snap.is_demo);
    }

    #[test]
    fn reject_recognition_from_previous_pick_or_manual_edit() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_arena_draft("MAGE");
        let before = tr.arena_draft.clone();
        assert!(same_pick(&before, &tr.arena_draft));
        let card = db.get_by_id("CS2_029").unwrap();
        tr.set_arena_choices("MAGE", vec![card.clone()], "手动".into());
        assert!(!same_pick(&before, &tr.arena_draft));
        tr.pick_arena_card(card);
        assert!(tr.arena_draft.current_choices.is_empty());
        assert!(!same_pick(&before, &tr.arena_draft));
    }

    #[test]
    fn partial_draft_keeps_slots_and_never_ranks_missing_card() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_arena_draft("MAGE");
        let card = db.get_by_id("CS2_029").unwrap();
        tr.arena_draft.pending_slots = Some([Some(card.clone()), None, db.get_by_id("CS2_024")]);
        tr.arena_draft.ocr_note = AUTO_DRAFT.into();
        let snap = tr.snapshot(&db);
        let advice = ai::card_hints(&snap, &Default::default());
        assert_eq!(
            advice
                .arena_picks
                .iter()
                .map(|p| p.slot)
                .collect::<Vec<_>>(),
            [0, 2]
        );
        assert!(advice.arena_picks.iter().all(|p| !p.recommended));
        let hs = HearthstoneWindow {
            handle: 0,
            is_foreground: true,
            is_minimized: false,
            rect: Default::default(),
            client: Default::default(),
        };
        let mut cfg = AppConfig::default_with_data_dir("").overlay;
        assert!(visible_panels(&cfg, Some(hs), &snap, false)[2]);
        cfg.auto_arena = false;
        assert!(!visible_panels(&cfg, Some(hs), &snap, false)[2]);
        tr.pick_arena_card(card);
        assert!(tr.arena_draft.pending_slots.is_none());
    }

    #[test]
    #[ignore = "需要前后两组三选一截图和官方卡库"]
    fn warrior_offer_after_pick() {
        use tracker::WindowRect;
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let dir = "target/release/data";
        let rt = SharedRuntime::new(
            AppConfig::default_with_data_dir(dir),
            CardDb::new(std::path::Path::new(dir)),
        );
        if std::env::var_os("HEARTHLEDGER_TEST_FEED").is_some() {
            *rt.pick_stats.write().unwrap() =
                ai::picks::PickStats::fetch(dir, false, "WARRIOR", false);
        }
        let window = |client| {
            Some(HearthstoneWindow {
                handle: 0,
                client,
                rect: client,
                is_minimized: false,
                is_foreground: true,
            })
        };
        let old = WindowRect {
            left: -716,
            right: 3100,
            top: -308,
            bottom: 1702,
        };
        let next = WindowRect {
            left: -600,
            right: 3224,
            top: -181,
            bottom: 1829,
        };
        ocr::tests::load_image("HEARTHLEDGER_PREVIOUS");
        let frame = ocr::draft_frame(old).unwrap();
        let card = rt.card_db.get_by_id("VAC_337").unwrap();
        {
            let mut tr = rt.tracker.lock().unwrap();
            tr.reset_arena_draft("WARRIOR");
            tr.set_arena_choices("WARRIOR", vec![card.clone(); 3], AUTO_DRAFT.into());
            tr.arena_draft.choice_frame = Some(frame.clone());
            tr.pick_arena_card(card.clone());
            assert!(tr
                .arena_draft
                .picked_frame
                .as_ref()
                .unwrap()
                .matches(&frame));
        }
        rt.recompute_snapshot_and_advice();
        let mut misses = 0;
        rt.poll_draft(&mut misses, || window(old));
        assert!(rt.advice.read().unwrap().arena_picks.is_empty());
        ocr::tests::load_image("HEARTHLEDGER_SCREENSHOT");
        assert!(!frame.matches(&ocr::draft_frame(next).unwrap()));
        // 即使选牌日志漏读、旧轮结果完整或只识别出部分位置，也不能复用它们。
        for partial in [false, true] {
            {
                let mut tr = rt.tracker.lock().unwrap();
                tr.set_arena_choices("WARRIOR", vec![card.clone(); 3], AUTO_DRAFT.into());
                tr.arena_draft.choice_frame = Some(frame.clone());
                if partial {
                    tr.arena_draft.current_choices.clear();
                    tr.arena_draft.pending_slots = Some([None, Some(card.clone()), None]);
                }
            }
            rt.recompute_snapshot_and_advice();
            rt.poll_draft(&mut misses, || window(next));
            assert!(rt.advice.read().unwrap().arena_picks.is_empty());
            assert!(rt
                .snapshot
                .read()
                .unwrap()
                .arena_draft
                .pending_slots
                .is_none());
        }
        rt.poll_draft(&mut misses, || window(next));
        let (_, adv) = rt.snapshot_with_advice();
        for p in &adv.arena_picks {
            eprintln!("{} {} {}", p.card.name, p.detail(), p.recommended);
        }
        assert_eq!(
            adv.arena_picks
                .iter()
                .map(|p| (p.slot, p.card.id.as_str()))
                .collect::<Vec<_>>(),
            [(0, "VAC_956"), (1, "END_020"), (2, "BE_044")]
        );
        assert!(!serde_json::to_string(&adv).unwrap().contains("final_score"));
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    fn legacy_config_and_visibility() {
        let cfg = AppConfig::default_with_data_dir("");
        let mut legacy = serde_json::to_value(cfg.overlay).unwrap();
        legacy.as_object_mut().unwrap().remove("show_in_background");
        legacy.as_object_mut().unwrap().remove("auto_arena");
        legacy.as_object_mut().unwrap().remove("hover_preview");
        legacy.as_object_mut().unwrap().remove("show_mulligan");
        legacy.as_object_mut().unwrap().remove("show_draft_scores");
        legacy["show_coach"] = false.into();
        legacy["always_show"] = true.into();
        let mut ov: OverlayConfig = serde_json::from_value(legacy).unwrap();
        assert!(ov.show_in_background);
        assert!(ov.auto_arena && ov.hover_preview);
        let mut hs = HearthstoneWindow {
            handle: 0,
            rect: Default::default(),
            client: Default::default(),
            is_minimized: false,
            is_foreground: true,
        };
        let mut snap = GameSnapshot::default();
        assert_eq!(visible_panels(&ov, Some(hs), &snap, false), [false; 3]);
        snap.mode = GameMode::ArenaDraft;
        assert_eq!(
            visible_panels(&ov, Some(hs), &snap, false),
            [false, true, false]
        );
        snap.arena_draft.current_choices.push(Default::default());
        assert_eq!(
            visible_panels(&ov, Some(hs), &snap, false),
            [false, true, true]
        );
        snap.mode = GameMode::ArenaMatch;
        snap.table.game_type = "GT_ARENA".into();
        ov.match_options.disabled_modes = vec!["GT_ARENA".into()];
        assert_eq!(visible_panels(&ov, Some(hs), &snap, false), [false; 3]);
        ov.match_options.disabled_modes.clear();
        assert_eq!(
            visible_panels(&ov, Some(hs), &snap, false),
            [true, true, false]
        );
        snap.is_mulligan = true;
        snap.my_hand = (1..=3)
            .map(|i| crate::gamestate::Entity {
                zone_pos: i,
                card_id: "CS2_029".into(),
                ..Default::default()
            })
            .collect();
        assert!(ov.show_mulligan && visible_panels(&ov, Some(hs), &snap, false)[2]);
        ov.show_mulligan = false;
        assert!(!visible_panels(&ov, Some(hs), &snap, false)[2]);
        snap.is_mulligan = false;
        assert_eq!(visible_panels(&ov, Some(hs), &snap, true), [false; 3]);
        ov.show_right = false;
        assert_eq!(
            visible_panels(&ov, Some(hs), &snap, false),
            [true, false, false]
        );
        hs.is_foreground = false;
        assert_eq!(
            visible_panels(&ov, Some(hs), &snap, false),
            [true, false, false]
        );
        ov.show_in_background = false;
        assert_eq!(visible_panels(&ov, Some(hs), &snap, false), [false; 3]);
        ov.show_in_background = true;
        assert_eq!(visible_panels(&ov, None, &snap, false), [false; 3]);
        hs.is_minimized = true;
        assert_eq!(visible_panels(&ov, Some(hs), &snap, false), [false; 3]);
        snap.is_demo = true;
        assert_eq!(
            visible_panels(&ov, None, &snap, false),
            [true, false, false]
        );
    }
}
