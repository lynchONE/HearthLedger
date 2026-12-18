use super::*;
use crate::carddb::CardDb;
use crate::gamestate::{GameTracker, OpponentHandCard};
use std::path::Path;
#[test]
fn prediction_fold_is_independent_and_badges_fit() {
    let mut snap = GameSnapshot::default();
    snap.mode = GameMode::ArenaMatch;
    snap.opponent.forecast.title = "可能携带".into();
    snap.opponent.forecast.rows = vec![DeckCardView::from(&crate::gamestate::Entity::default()); 30];
    let mut panel = Panel::default();
    let full_h = panel.ideal_height(&snap, true);
    panel.folded[5] = true;
    let folded_h = panel.ideal_height(&snap, true);
    assert!(folded_h < full_h);
    assert!(!panel.folded[0]);
    for n in 1..=12 {
        let mut end = 0.;
        for i in 0..n {
            let rect = opponent_bounds(300., i, n);
            assert!(rect.left >= end && rect.right <= 300. && rect.top >= 0. && rect.bottom <= 90.);
            end = rect.right;
        }
    }
}

#[test]
fn unified_scroll_and_minimize_and_fold_behave_like_firestone() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    crate::logwatch::load_demo_scenario("constructed", &mut tr, &db);
    let mut s = tr.snapshot(&db);
    s.my_deck_remaining = vec![s.my_deck_remaining[0].clone(); 30];
    s.my_played_cards = s.my_deck_remaining.clone();
    let mut panel = Panel::default();
    let full = panel.ideal_height(&s, false);
    assert!(full > 1000.0);
    // 最小化为 56×56 圆标
    panel.minimized = true;
    assert_eq!(panel.ideal_height(&s, false), MIN_ICON_SIZE);
    panel.minimized = false;
    // 模拟统一滚动容器
    panel.max_scroll = full - 460.0;
    assert!(!panel.scroll(120)); // 已在顶部
    for _ in 0..40 {
        panel.scroll(-120);
    }
    assert!((panel.scroll_y - panel.max_scroll).abs() < 0.01);
    assert!(panel.scroll(120));
    // 折叠「其他」区应精确减少 30 * CARD_STEP
    let before = panel.ideal_height(&s, false);
    panel.folded[2] = true;
    let after = panel.ideal_height(&s, false);
    assert!((before - after - 30.0 * CARD_STEP).abs() < 0.01);
    panel.folded[2] = false;
    assert!((panel.ideal_height(&s, false) - before).abs() < 0.01);
    // 演示场景包含炸弹与疫病
    assert_eq!(s.my_inserts.bombs, 1);
    assert_eq!(s.opp_inserts.plagues, 1);
    assert_eq!(s.opp_inserts.history[0].card.name, "鲜血疫病");
}

#[test]
#[ignore = "输出两侧真实 Direct2D 渲染，需本机官方卡库"]
fn tracker_images() {
    use windows::Win32::{Graphics::Imaging::*, System::Com::*};
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
    }
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap() };
    let res = D2dResources::new().unwrap();
    let path = Path::new("target/release/data");
    let db = CardDb::new(path);
    let cache = Arc::new(TileCache::new(path, db.images.clone()));
    let portraits = Arc::new(TileCache::portraits(path, db.images.clone()));
    let mut tr = GameTracker::new(vec![]);
    crate::logwatch::load_demo_scenario("constructed", &mut tr, &db);
    let mut s = tr.snapshot(&db);
    s.table.options.spent = false;
    s.my_class = "MAGE".into();
    s.my_class_cn = "法师".into();
    s.opp_class = "HUNTER".into();
    s.opp_class_cn = "猎人".into();
    s.opp_deck_count = 18;
    s.opp_hand = (0..10)
        .map(|i| OpponentHandCard {
            entity_id: i,
            zone_pos: i + 1,
            drawn_turn: i * 2,
            is_coin: i == 2,
            is_created: i == 4,
            known_name: String::new(),
            known_id: String::new(),
            clue: Default::default(),
            cost: 0,
            ..Default::default()
        })
        .collect();
    s.turn = 19;
    s.step = "MAIN_ACTION".into();
    s.opp_hand[1].clue.replaced = true;
    s.opp_hand[2].known_id = "GAME_005".into();
    s.opp_hand[3].clue.rule = "抽一张野兽牌".into();
    s.opp_hand[3].drawn_by_effect = true;
    s.opp_hand[4].seq_index = 1;
    s.opp_hand[5].clue.returned = true;
    s.opp_hand[5].known_id = "CS2_033".into();
    s.opp_hand[6].clue.forged = true;
    s.opp_hand[6].clue = crate::opponent::Clue {
        source_id: "BE_114".into(),
        origin: "生成 · 暗影塑形".into(),
        rule: "拼装一张随从牌".into(),
        changes: "来源效果减 2 费".into(),
        ..Default::default()
    };
    s.opp_hand[8].clue.forged = true;
    let clue = db.opponent_preview(&s.opp_hand[6], "HUNTER", true, "FT_WILD");
    // 纯净 Firestone 默认配置下关闭对手预测
    let mut s_forecast = s.clone();
    let model = crate::opponent::forecast::Pool::Arena(false, "HUNTER".into()).load(path, &db);
    s_forecast.opponent.forecast = model.predict(&[], &db);
    s.opp_hand[5].known_name = "水元素".into();
    s.opp_hand[5].cost = 4;
    s.opp_name = "对手".into();
    s.my_deck_name = "奥术法师".into();
    let mut draft = GameTracker::new(vec![]);
    draft.reset_arena_draft("HUNTER");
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
        "CORE_AT_062",
        "END_013",
    ] {
        draft.pick_arena_card(db.get_by_id(id).unwrap());
    }
    let arena = draft.snapshot(&db);
    s.my_stats.dead = 7;
    s.opp_stats.dead = 12;
    s.my_stats.spells = 6;
    s.my_stats.schools.insert("火焰".into(), 3);
    s.my_stats.schools.insert("冰霜".into(), 2);
    s.my_stats.schools.insert("奥术".into(), 1);
    s.my_stats.cult = true;
    s.my_stats.cult_stats = Some((12, 12));
    s.my_stats.cthun = 1;
    s.my_stats.fragments = 5;
    s.my_stats.shattered = true;
    s.opp_stats.excavate = 2;
    s.opp_stats.spells = 3;
    s.opp_stats.schools.insert("自然".into(), 1);
    let mut start = GameTracker::new(vec![]);
    start.reset_match();
    start.mode = GameMode::ArenaMatch;
    start.step = "BEGIN_MULLIGAN".into();
    start
        .arena_draft
        .picked_cards
        .push(db.get_by_id("BE_207").unwrap());
    for (i, id) in ["WW_418", "VAC_960", "TIME_EVENT_997"].into_iter().enumerate() {
        let mut e = crate::gamestate::Entity {
            id: i as i32 + 10,
            card_id: id.into(),
            zone_pos: i as i32 + 1,
            zone: "HAND".into(),
            controller: 1,
            ..Default::default()
        };
        e.enrich_from_db(&db);
        start.entities.insert(e.id, e);
    }
    let opening = start.snapshot(&db);
    let tips = crate::ai::card_hints(&opening, &Default::default());
    assert_eq!(
        tips.mulligan_tips.iter().map(|t| t.keep).collect::<Vec<_>>(),
        [Some(false), Some(true), Some(false)]
    );
    let mut back = opening.clone();
    let mut fourth = crate::gamestate::Entity {
        card_id: "BE_207".into(),
        zone_pos: 4,
        ..Default::default()
    };
    fourth.enrich_from_db(&db);
    back.my_hand.push(fourth);
    back.my_deck_remaining.clear();
    back.my_hand.push(crate::gamestate::Entity {
        card_id: "GAME_005".into(),
        zone_pos: 5,
        ..Default::default()
    });
    let second = crate::ai::card_hints(&back, &Default::default());
    assert_eq!(second.mulligan_tips.len(), 4);
    assert_eq!(second.mulligan_tips[1].keep, Some(false));
    s.opp_played_cards = arena.my_deck_remaining.clone();
    s.opp_secrets = vec![crate::gamestate::ActiveSecret {
        entity_id: 100,
        class_id: "HUNTER".into(),
        played_turn: 14,
        possible_names: ["爆炸陷阱", "冰冻陷阱", "毒蛇陷阱", "狙击"]
            .map(String::from)
            .to_vec(),
    }];
    let secret = db.secret_preview(&s.opp_secrets[0]).unwrap();
    assert_eq!(secret.candidates.len(), 4);
    assert!(secret
        .candidates
        .iter()
        .all(|c| s.opp_secrets[0].possible_names.contains(&c.name)));
    let mut warrior = s.clone();
    warrior.my_inserts = Default::default();
    warrior.my_class = "WARRIOR".into();
    warrior.my_class_cn = "战士".into();
    warrior.my_deck_name = "战士 · 竞技场".into();
    let make = |id, cid: &str| {
        let mut e = crate::gamestate::Entity {
            id,
            card_id: cid.into(),
            zone_pos: id,
            ..Default::default()
        };
        e.enrich_from_db(&db);
        e
    };
    warrior.my_hand = vec![
        make(1, "WW_346"),
        make(2, "TTN_468"),
        make(3, "TTN_753"),
        make(4, "WW_433"),
    ];
    warrior.my_deck_remaining = [
        "WW_001", "DEEP_008", "WW_334", "WW_380", "TTN_753", "TTN_467", "TIME_715",
    ]
    .into_iter()
    .map(|id| DeckCardView::from(&make(8, id)))
    .collect();
    warrior.my_deck_count = 7;
    for v in &mut warrior.my_deck_remaining {
        v.draw_prob_pct = 100. / 7.;
    }
    let mut linked = db.card_preview(db.get_by_id("TTN_468").unwrap(), "WARRIOR", true);
    linked.impact = Some(std::rc::Rc::new(db.impact(&warrior, 2).unwrap()));
    assert_eq!(linked.impact.as_ref().unwrap().groups[0].hits.len(), 1);
    assert_eq!(linked.impact.as_ref().unwrap().groups[1].hits.len(), 4);
    let mut heroes = GameSnapshot::default();
    heroes.mode = GameMode::ArenaDraft;
    heroes.arena_draft.draft_mode = "DRAFTING".into();
    heroes.arena_draft.hero_rows = crate::ai::picks::heroes::HeroStats::default()
        .rows(false, &["MAGE", "DEATHKNIGHT", "ROGUE"].map(String::from));
    for (i, row) in heroes.arena_draft.hero_rows.iter_mut().enumerate() {
        row.estimated_pick = Some(10. + 7. * i as f64);
        row.win_rate = Some(51. + i as f64);
        row.recommended = row.class == "DEATHKNIGHT";
    }
    heroes.arena_draft.hero_rows.reverse();
    let mut ordered = warrior.clone();
    ordered.deck_order = ["BE_999", "BE_554", "VAC_408"]
        .into_iter()
        .enumerate()
        .map(|(i, cid)| {
            let card = DeckCardView::from(&make(20 + i as i32, cid));
            ordered.my_deck_remaining.push(card.clone());
            crate::deck_order::Positioned {
                label: if i == 0 { "下一张" } else { "库底" }.into(),
                source: "K9-0型机械狗".into(),
                entity: 20 + i as i32,
                card,
            }
        })
        .collect();
    ordered.my_deck_count = ordered.my_deck_remaining.len() as i32;
    for c in &mut ordered.my_deck_remaining {
        c.draw_prob_pct = if c.card_id == "BE_999" { 100. } else { 0. };
    }
    let mut dk = s.clone();
    dk.my_class = "DEATHKNIGHT".into();
    dk.my_class_cn = "死亡骑士".into();
    dk.my_deck_name = "疫病死亡骑士".into();
    dk.my_stats.progress.rune_label = "冰邪邪".into();
    dk.my_stats.progress.corpses_spent = 6;
    dk.my_stats.corpses = 4;
    dk.my_stats.progress.summarize();
    let mut aura = dk.table.right[0].clone();
    aura.entity = 800;
    aura.card = crate::opponent::row(db.get_by_id("TTN_850e1").unwrap(), 1, true);
    aura.card.art_override = "TTN_850".into();
    aura.sequence = 0;
    aura.kind = "附加";
    aura.stat = "本局".into();
    dk.table.right.insert(0, aura);
    dk.my_graveyard = dk.my_played_cards.clone();
    let mut s_opt = s.clone();
    s_opt.table.options.show_draw_prob = true;
    s_opt.table.options.mana = true;
    s_opt.table.options.spent = true;
    s_opt.table.options.board = true;
    let secret_items = crate::ui::build_secret_cards(&s, &db);
    let mut dk_opt = dk.clone();
    dk_opt.table.options.graveyard = true;
    let mut s_left_pure = s.clone();
    s_left_pure.opp_name = "暗影猎手".into();
    let mut s_feat = s.clone();
    if let Some(first) = s_feat.my_hand.get_mut(0) {
        first.has_base_stats = true;
        first.base_cost = first.cost + 2;
        first.card_type = "MINION".into();
        first.zone = "HAND".into();
        first.base_attack = 2;
        first.base_health = 3;
        first.attack = 4;
        first.health = 5;
        first.stolen = true;
    }
    if let Some(second) = s_feat.my_hand.get_mut(1) {
        second.has_base_stats = true;
        second.base_cost = (second.cost - 1).max(0);
        second.trace.changed = true;
        second.deck.original = "CS2_029".into();
        second.trace.prior_faces = vec!["火球术".into()];
    }
    if let Some(p) = s_feat.my_played_cards.get_mut(0) {
        p.countered = true;
    }
    s_feat.deck_wr = (13, 8);
    s_feat.matchup_wr = (3, 1);
    s_feat.my_max_mana_cap = 11;
    s_feat.my_hero_max_hp = 40;
    s_feat.opp_max_mana_cap = 20;
    s_feat.current_choices = ["CS2_029", "CS2_024", "CS2_032"]
        .into_iter()
        .filter_map(|id| db.get_by_id(id))
        .enumerate()
        .map(|(i, c)| {
            let mut r = crate::opponent::row(c, 1, false);
            if i == 0 {
                r.discover_note = "选取 48.2%".into();
            }
            r
        })
        .collect();
    s_feat.my_stats.progress.elemental_streak = 3;
    s_feat.my_stats.progress.combo_played = 2;
    s_feat.my_stats.progress.other_class_played = 4;
    s_feat.my_stats.progress.has_ceaseless_expanse = true;
    s_feat.my_stats.progress.ceaseless_count = 37;
    s_feat.quests = crate::config::AppConfig::default_with_data_dir("").quests;
    let demo_arena_sess = widgets::ArenaSessionSummary {
        wins: 4,
        losses: 1,
        recent: vec![
            ("MAGE".into(), true),
            ("HUNTER".into(), true),
            ("DEATHKNIGHT".into(), false),
            ("WARRIOR".into(), true),
            ("PALADIN".into(), true),
        ],
    };
    let mut bg_tr = GameTracker::new(vec![]);
    crate::logwatch::load_demo_scenario("battlegrounds", &mut bg_tr, &db);
    let bg_snap = bg_tr.snapshot(&db);
    let _ = &s_forecast;
    for (name, snap, left) in [
        ("right", &s, false),
        ("right-feat", &s_feat, false),
        ("right-opt", &s_opt, false),
        ("left", &s_left_pure, true),
        ("dk", &dk_opt, false),
        ("deck-order", &ordered, false),
        ("linked-rows", &warrior, false),
        ("badges", &s, false),
        ("discover", &s_feat, false),
        ("max-resources", &s_feat, false),
        ("bg-left", &bg_snap, true),
        ("bg-right", &bg_snap, false),
        ("quests-widget", &s_feat, false),
        ("arena-session", &s_feat, false),
        ("secrets-widget", &s, false),
        ("secrets-min", &s, false),
        ("board-order", &s, false),
        ("timer-widget", &s, false),
        ("counters-my", &s, false),
        ("counters-ext", &s_feat, false),
        ("counters-opp", &s, true),
        ("minimized", &s, false),
        ("heroes", &heroes, false),
        ("arena", &arena, false),
        ("compact", &s, false),
        ("linked", &warrior, false),
        ("clue", &s, false),
        ("opening", &opening, false),
        ("second", &back, false),
        ("school", &s, false),
        ("cthun", &s, false),
        ("secrets", &s, false),
    ] {
        let mut panel = Panel::default();
        if name == "dk" {
            panel.folded[6] = false;
        }
        if name == "minimized" || name == "secrets-min" {
            panel.minimized = true;
        }
        if name == "linked-rows" {
            panel.impact = linked.impact.clone();
        }
        let preview = matches!(name, "secrets" | "clue" | "linked");
        let (w, h) = match name {
            "heroes" => (227., panel.ideal_height(snap, false)),
            "badges" => (372., 90.),
            "discover" => (840., 42.),
            "max-resources" => {
                let (_, rw, rh) = widgets::max_resources_window_size(snap);
                (rw.max(84.), rh.max(26.))
            }
            "bg-left" | "bg-right" => (260., 480.),
            "quests-widget" => {
                let (_, qw, qh) = widgets::quests_window_size(snap);
                (qw.max(227.), qh.max(60.))
            }
            "arena-session" => widgets::arena_session_window_size(),
            "secrets-widget" => (227., widgets::secrets_ideal_height(&secret_items)),
            "secrets-min" => (SECRETS_MIN_SIZE, SECRETS_MIN_SIZE),
            "board-order" => (960., 540.),
            "timer-widget" => (164., 92.),
            "counters-my" | "counters-ext" => {
                let (_, cw, ch) = widgets::counters_window_size(snap, false);
                (cw.max(60.), ch.max(64.))
            }
            "counters-opp" => {
                let (_, cw, ch) = widgets::counters_window_size(snap, true);
                (cw.max(60.), ch.max(64.))
            }
            "minimized" => (MIN_ICON_SIZE, MIN_ICON_SIZE),
            "right-opt" => (270., panel.ideal_height(snap, false).min(900.)),
            "clue" => (clue.width(), clue.height()),
            "linked" => (linked.width(), linked.height()),
            "opening" => (1134., 48.),
            "second" => (1218., 48.),
            "school" => (268., 266.),
            "cthun" => (268., 210.),
            "secrets" => (secret.width(), secret.height()),
            "compact" => (227., 370.),
            _ => (227., panel.ideal_height(snap, left).min(900.)),
        };
        let (pw, ph) = ((w * 1.5).ceil() as u32, (1.5 * h).ceil() as u32);
        let bmp = unsafe {
            factory
                .CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .unwrap()
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: 144.,
            dpiY: 144.,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let rt = unsafe { res.d2d_factory.CreateWicBitmapRenderTarget(&bmp, &props).unwrap() };
        let mut bitmaps = HashMap::new();
        let mut hits = vec![];
        for _ in 0..2 {
            hits.clear();
            panel.begin_draw();
            let mut tiles = TileRenderer {
                hits: &mut hits,
                panel: &mut panel,
                bitmaps: &mut bitmaps,
                cache: if preview { &portraits } else { &cache },
                on_tile_loaded: Arc::new(|| {}),
            };
            if name == "secrets-widget" || name == "secrets-min" {
                widgets::render_secrets_helper(
                    &rt,
                    &res,
                    &mut tiles,
                    &secret_items,
                    snap.opp_secrets.len(),
                    true,
                    w,
                    h,
                )
                .unwrap();
            } else if name == "board-order" {
                widgets::render_board_order(&rt, &res, snap, w, h).unwrap();
                break;
            } else if name == "max-resources" {
                widgets::render_max_resources(&rt, &res, snap).unwrap();
                break;
            } else if name == "discover" {
                render_badges(&rt, &res, &mut tiles, snap, &tips, w, h).unwrap();
                break;
            } else if name == "bg-left" {
                render_left_overlay(&rt, &res, &mut tiles, snap, w, h, false).unwrap();
            } else if name == "bg-right" {
                render_right_overlay(&rt, &res, &mut tiles, snap, w, h).unwrap();
            } else if name == "quests-widget" {
                widgets::render_quests_widget(&rt, &res, snap, w, h).unwrap();
                break;
            } else if name == "arena-session" {
                widgets::render_arena_session_widget(&rt, &res, &demo_arena_sess, w, h).unwrap();
                break;
            } else if name == "timer-widget" {
                widgets::render_turn_timer(&rt, &res, snap, w, h).unwrap();
                break;
            } else if name == "counters-my" || name == "counters-ext" || name == "counters-opp" {
                widgets::render_counters(&rt, &res, &mut tiles, snap, left).unwrap();
            } else if name == "badges" {
                render_badges(&rt, &res, &mut tiles, snap, &tips, w, h).unwrap();
                assert_eq!(hits.len(), 10);
            } else if snap.opening_count() > 0 {
                render_badges(
                    &rt,
                    &res,
                    &mut tiles,
                    snap,
                    if name == "opening" { &tips } else { &second },
                    w,
                    h,
                )
                .unwrap();
                break;
            } else if matches!(name, "cthun" | "school") {
                counter_detail(&rt, &res, snap, false, if name == "school" { 1 } else { 4 }, w, h).unwrap();
                break;
            } else if preview {
                render_card_preview(
                    &rt,
                    &res,
                    &mut tiles,
                    if name == "linked" {
                        &linked
                    } else if name == "clue" {
                        &clue
                    } else {
                        &secret
                    },
                    w,
                    h,
                    false,
                )
                .unwrap();
            } else {
                render(&rt, &res, &mut tiles, snap, w, h, left).unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(350));
        }
        if matches!(name, "right" | "right-opt" | "left" | "dk" | "deck-order" | "arena" | "compact") {
            assert!(!hits.is_empty(), "{name} should have card hits");
            if name == "deck-order" {
                assert_eq!(hits.iter().filter(|h| h.id.starts_with("order:")).count(), 3);
            }
            if name == "compact" {
                assert!(panel.max_scroll > 0.0);
                assert!(panel.scroll(-120));
                assert!(panel.scroll_y > 0.0);
            }
        }
        if name == "linked-rows" {
            assert!(hits.iter().any(|h| h.id == "hand:2:TTN_468"));
        }
        assert!(hits.iter().all(|r| r.rect.bottom <= h + 1.0));
        let mut pixels = vec![0; (pw * ph * 4) as usize];
        unsafe {
            bmp.CopyPixels(std::ptr::null(), pw * 4, &mut pixels).unwrap();
        }
        std::fs::write(
            format!("target/tracker-{name}.png"),
            crate::ocr::encode_bgra_to_png(&pixels, pw, ph).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "指定本机包含完整换牌过程的 Power.log"]
fn opening_replay() {
    use std::io::BufRead;
    let path = std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap();
    let db = CardDb::new(Path::new("target/release/data"));
    let mut parser = crate::parser::power::PowerParser::new();
    let mut tr = GameTracker::new(vec![]);
    let dir = Path::new(&path).parent().unwrap();
    let arena = std::fs::read_to_string(dir.join("Arena.log")).unwrap_or_default();
    let decks = std::fs::read_to_string(dir.join("Decks.log")).unwrap_or_default();
    let mut arena_lines = arena.lines().peekable();
    let mut deck_lines = decks.lines().peekable();
    let mut started = false;
    let mut finished = 0;
    for line in std::io::BufReader::new(std::fs::File::open(path).unwrap())
        .lines()
        .map_while(Result::ok)
    {
        if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
            let stamp = line.split_whitespace().nth(1);
            while let Some(entry) = arena_lines.next_if(|l| l.split_whitespace().nth(1) <= stamp) {
                crate::parser::arena::parse_arena_log_line(entry, &mut tr, &db);
            }
            while let Some(entry) = deck_lines.next_if(|l| l.split_whitespace().nth(1) <= stamp) {
                crate::parser::arena::parse_decks_log_line(entry, &mut tr, &db);
            }
            started = true;
        }
        if !started {
            continue;
        }
        if line.contains("GameState.SendChoices() - id=") && line.contains("ChoiceType=MULLIGAN") {
            let snap = tr.snapshot(&db);
            let adv = crate::ai::card_hints(&snap, &Default::default());
            println!(
                "opening {:?} with {} known deck rows {:?}",
                snap.mode,
                snap.my_deck_remaining.len(),
                adv.steps
            );
            assert!(matches!(adv.mulligan_tips.len(), 3 | 4));
            assert!(parser.parse_line(&line, &mut tr, &db));
            assert!(!tr.snapshot(&db).is_mulligan);
            finished += 1;
            continue;
        }
        parser.parse_line(&line, &mut tr, &db);
        if line.contains("GameState.DebugPrintPower()") && line.contains("tag=STATE value=COMPLETE") {
            let snap = tr.snapshot(&db);
            println!(
                "spells {} vs {}, schools {:?} vs {:?}, minions lost {} vs {}",
                snap.my_stats.spells,
                snap.opp_stats.spells,
                snap.my_stats.schools,
                snap.opp_stats.schools,
                snap.my_stats.dead,
                snap.opp_stats.dead
            );
        }
    }
    assert!(finished > 0);
}

#[test]
#[ignore = "对战日志回放，验证战吼按真实手牌、场上位置和剩余牌库联动"]
fn impact_replay() {
    use crate::carddb::impact::Zone;
    use std::io::BufRead;
    let path = std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap();
    let db = CardDb::new(Path::new("target/release/data"));
    let mut parser = crate::parser::power::PowerParser::new();
    let mut tr = GameTracker::new(vec![]);
    let dir = Path::new(&path).parent().unwrap();
    let decks = std::fs::read_to_string(dir.join("Decks.log")).unwrap();
    let mut codes = decks.lines().peekable();
    let mut seen = std::collections::BTreeSet::new();
    let mut checks = 0;
    for line in std::io::BufReader::new(std::fs::File::open(path).unwrap())
        .lines()
        .map_while(Result::ok)
    {
        if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
            let stamp = line.split_whitespace().nth(1);
            while let Some(entry) = codes.next_if(|l| l.split_whitespace().nth(1) <= stamp) {
                crate::parser::arena::parse_decks_log_line(entry, &mut tr, &db);
            }
        }
        if !parser.parse_line(&line, &mut tr, &db) || !line.contains("tag=STEP value=MAIN_ACTION") {
            continue;
        }
        let snap = tr.snapshot(&db);
        for e in &snap.my_hand {
            let Some(a) = db.impact(&snap, e.id) else {
                continue;
            };
            assert!(!a.matches(Zone::Hand, e.id, &e.card_id));
            seen.insert(e.name.clone());
            for t in a.groups.iter().flat_map(|g| &g.hits) {
                let ok = match t.zone {
                    Zone::Hand => snap
                        .my_hand
                        .iter()
                        .any(|h| h.id == t.entity && h.zone_pos == t.position),
                    Zone::Deck => snap
                        .my_deck_remaining
                        .iter()
                        .any(|d| d.card_id == t.card_id && d.remaining == t.count && d.remaining > 0),
                    Zone::Played => snap.my_played_cards.iter().any(|p| p.card_id == t.card_id),
                    Zone::Friend | Zone::Enemy => {
                        let side = if t.zone == Zone::Friend {
                            &snap.my_board
                        } else {
                            &snap.opp_board
                        };
                        let m = side.iter().find(|m| m.id == t.entity).unwrap();
                        if e.card_id == "YOG_501" || e.card_id == "DEEP_019" {
                            assert!(m.damage > 0);
                        }
                        if e.card_id == "WW_346" {
                            assert_eq!(t.zone, Zone::Enemy);
                        }
                        !m.dormant && m.zone_pos == t.position
                    }
                };
                assert!(ok);
                checks += 1;
            }
        }
    }
    eprintln!("impact replay {checks} matches {seen:?}");
    assert!(checks > 0);
}
