use super::*;
use crate::carddb::CardDb;
use crate::gamestate::{GameTracker, OpponentHandCard};
use std::path::Path;
#[test]
fn long_lists_keep_all_sections_and_reach_last_row() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    crate::logwatch::load_demo_scenario("constructed", &mut tr, &db);
    let mut s = tr.snapshot(&db);
    s.my_deck_remaining = vec![s.my_deck_remaining[0].clone(); 30];
    s.my_played_cards = s.my_deck_remaining.clone();
    let mut panel = Panel::default();
    let (visible, step) = panel.layout(&s, false, 490.);
    assert!(visible.iter().all(|&v| v > 0));
    assert!(step >= MIN_STEP);
    assert!(step * (visible.iter().sum::<usize>() as f32) + panel.fixed(&s, false) <= 490.1);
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
            cost: 0,
        })
        .collect();
    s.turn = 19;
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
    let tips = crate::ai::evaluate_local(&opening, "", "");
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
    let second = crate::ai::evaluate_local(&back, "", "");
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
    for (name, snap, left) in [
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
        let preview = name == "secrets";
        let (w, h) = match name {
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
                assert_eq!(hits.len(), 7);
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
                render_card_preview(&rt, &res, &mut tiles, &secret, w, h, false).unwrap();
            } else {
                render(&rt, &res, &mut tiles, snap, w, h, left).unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(350));
        }
        if !preview && !matches!(name, "icons" | "opening" | "second" | "cthun" | "school") {
            assert!(!hits.is_empty());
            let top = panel.regions[0].top;
            assert!(panel.interact(top + 5., 0));
            assert!(panel.folded[0]);
            assert!(panel.interact(top + 5., 0));
            assert!(!panel.folded[0]);
        }
        if name == "compact" {
            assert!(panel.interact(panel.regions[0].top + BAR + 1., -120));
            assert!(panel.start[0] > 0);
        }
        if left {
            assert!(hits.iter().any(|h| h.id == "secret:100:4"));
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
            let adv = crate::ai::evaluate_local(&snap, "", "");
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
