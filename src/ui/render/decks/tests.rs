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
    let (visible, _, _, _) = panel.layout(&snap, true, 500.);
    assert_eq!(visible[0], 6);
    panel.folded[3] = true;
    assert_eq!(panel.rows(&snap, true), [0, 0, 1, 0, 0, 0, 0]);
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
fn long_lists_keep_all_sections_and_reach_last_row() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    crate::logwatch::load_demo_scenario("constructed", &mut tr, &db);
    let mut s = tr.snapshot(&db);
    s.my_deck_remaining = vec![s.my_deck_remaining[0].clone(); 30];
    s.my_played_cards = s.my_deck_remaining.clone();
    let mut panel = Panel::default();
    let (visible, step, _, _) = panel.layout(&s, false, 490.);
    assert!(visible[..4].iter().all(|&v| v > 0));
    assert_eq!(s.my_inserts.bombs, 1);
    assert_eq!(s.opp_inserts.plagues, 1);
    assert_eq!(s.opp_inserts.history[0].card.name, "鲜血疫病");
    assert!(step >= MIN_STEP);
    assert!(step * (visible.iter().sum::<usize>() as f32) + panel.fixed(&s, false) <= 490.1);
    s.opp_secrets = vec![
        crate::gamestate::ActiveSecret {
            entity_id: 10,
            class_id: "MAGE".into(),
            played_turn: 1,
            possible_names: vec![]
        };
        5
    ];
    s.opponent.forecast.title = "指定套牌".into();
    s.opponent.forecast.rows = s.my_played_cards.clone();
    let (_, pitch, n, _) = panel.layout(&s, true, 530.);
    assert!(pitch >= MIN_STEP && (1..5).contains(&n));
    s.deck_order = vec![
        crate::deck_order::Positioned {
            entity: 1,
            label: "库顶".into(),
            source: String::new(),
            card: s.my_deck_remaining[0].clone()
        };
        5
    ];
    let (_, pitch, n, _) = panel.layout(&s, false, 460.);
    assert!(pitch >= MIN_STEP && (1..5).contains(&n));
    let limit = 30 - visible[2];
    panel.regions.push(Region {
        slot: 2,
        top: 200.,
        bottom: 350.,
        limit,
    });
    assert!(!panel.interact(250., 0));
    for _ in 0..20 {
        assert!(panel.interact(250., -120));
    }
    assert_eq!(panel.start[2], limit);
    let full = panel.ideal_height(&s, false);
    assert!(panel.interact(207., 0));
    assert_eq!(panel.start[2], 0);
    assert_eq!(panel.ideal_height(&s, false), full - 30. * STEP);
    assert!(panel.interact(207., 0));
    assert_eq!(panel.ideal_height(&s, false), full);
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
    s.table.options.spent = true;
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
        })
        .collect();
    s.turn = 19;
    s.step = "MAIN_ACTION".into();
    s.opp_hand[1].clue.replaced = true;
    s.opp_hand[2].known_id = "GAME_005".into();
    s.opp_hand[3].clue.rule = "抽一张野兽牌".into();
    s.opp_hand[5].clue.returned = true;
    s.opp_hand[5].known_id = "CS2_033".into();
    s.opp_hand[6].clue = crate::opponent::Clue {
        source_id: "BE_114".into(),
        origin: "生成 · 暗影塑形".into(),
        rule: "拼装一张随从牌".into(),
        changes: "来源效果减 2 费".into(),
        ..Default::default()
    };
    s.opp_hand[8].clue.forged = true;
    let clue = db.opponent_preview(&s.opp_hand[6], "HUNTER", true, "FT_WILD");
    let model = crate::opponent::forecast::Pool::Arena(false, "HUNTER".into()).load(path, &db);
    s.opponent.forecast = model.predict(&[], &db);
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
    aura.sequence = 0;
    aura.kind = "附加";
    aura.stat = "本局".into();
    dk.table.right.insert(0, aura);
    dk.my_graveyard = dk.my_played_cards.clone();
    for (name, snap, left) in [
        ("graveyard", &dk, false),
        ("deck-order", &ordered, false),
        ("heroes", &heroes, false),
        ("hero-badges", &heroes, false),
        ("linked", &warrior, false),
        ("linked-rows", &warrior, false),
        ("badges", &s, false),
        ("clue", &s, false),
        ("icons", &s, false),
        ("opening", &opening, false),
        ("second", &back, false),
        ("school", &s, false),
        ("cthun", &s, false),
        ("right", &s, false),
        ("left", &s, true),
        ("arena", &arena, false),
        ("compact", &s, false),
        ("secrets", &s, false),
    ] {
        let mut panel = Panel::default();
        if name == "graveyard" {
            panel.folded[7] = false;
        }
        if name == "linked-rows" {
            panel.impact = linked.impact.clone();
        }
        let preview = matches!(name, "secrets" | "clue" | "linked");
        let (w, h) = match name {
            "heroes" => (250., panel.ideal_height(snap, false)),
            "hero-badges" => (690., 39.),
            "badges" => (372., 90.),
            "clue" => (clue.width(), clue.height()),
            "linked" => (linked.width(), linked.height()),
            "icons" => (310., HEAD + stats::height(&s, false)),
            "opening" => (1134., 48.),
            "second" => (1218., 48.),
            "school" => (268., 266.),
            "cthun" => (268., 210.),
            "secrets" => (secret.width(), secret.height()),
            "compact" => (250., 370.),
            _ => (310., panel.ideal_height(snap, left).min(900.)),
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
            if name == "icons" {
                unsafe {
                    rt.BeginDraw();
                    rt.Clear(Some(&rgba(19, 16, 26, 1.)));
                }
                header(&rt, &res, snap, w, false);
                stats::ribbon(&rt, &res, &mut tiles, snap, false, w, HEAD);
                unsafe {
                    rt.EndDraw(None, None).unwrap();
                }
                assert_eq!(hits.len(), 9);
                assert!(hits.iter().any(|hit| hit.id == "counter:right:12"));
                assert!(hits.iter().any(|hit| hit.id == "counter:right:11"));
            } else if name == "hero-badges" {
                render_badges(&rt, &res, &mut tiles, snap, &AiAdvice::default(), w, h).unwrap();
                assert!(hits.is_empty());
                break;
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
        if !preview
            && !matches!(
                name,
                "badges" | "icons" | "opening" | "second" | "cthun" | "school" | "heroes" | "hero-badges"
            )
        {
            assert!(!hits.is_empty());
            let top = panel.regions[0].top;
            assert!(panel.interact(top + 5., 0));
            let slot = if name == "deck-order" {
                3
            } else if !left && !snap.my_inserts.active.is_empty() {
                4
            } else {
                0
            };
            assert!(panel.folded[slot]);
            assert!(panel.interact(top + 5., 0));
            assert!(!panel.folded[slot]);
            if name == "graveyard" {
                assert!(hits
                    .iter()
                    .any(|hit| hit.id.starts_with("board:false:800:TTN_850e1")));
                let top = panel.regions.iter().find(|r| r.slot == 7).unwrap().top;
                assert!(panel.interact(top + 5., 0));
                assert!(panel.folded[7] && !panel.folded[2]);
            }
            if name == "deck-order" {
                assert_eq!(hits.iter().filter(|h| h.id.starts_with("order:")).count(), 3);
            }
        }
        if name == "linked-rows" {
            assert!(hits.iter().any(|h| h.id == "hand:2:TTN_468"));
        }
        if name == "compact" {
            let deck = panel.regions.iter().find(|r| r.slot == 0).unwrap();
            assert!(panel.interact(deck.top + BAR + 1., -120));
            assert!(panel.start[0] > 0);
        }
        if left {
            assert!(hits.iter().any(|h| h.id == "secret:100:4"));
            assert!(hits
                .iter()
                .any(|h| h.id.starts_with("insert:true:true:TTN_450t3:")));
            assert!(hits
                .iter()
                .any(|h| h.id.starts_with("insert:true:false:TTN_450t:")));
        } else if name == "right" {
            assert!(hits
                .iter()
                .any(|h| h.id.starts_with("insert:false:true:BOT_511t:")));
        }
        assert!(hits.iter().all(|r| r.rect.bottom <= h));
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
