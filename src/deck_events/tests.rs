use super::*;
use crate::parser::power::PowerParser;
use std::path::Path;

#[derive(Default)]
struct Replay {
    parser: PowerParser,
}

impl Replay {
    fn feed(&mut self, tr: &mut GameTracker, db: &CardDb, lines: &[&str]) {
        for line in lines {
            self.parser
                .parse_line(&format!("GameState.DebugPrintPower() - {line}"), tr, db);
        }
    }
}

fn setup() -> (GameTracker, CardDb, Replay) {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    let mut replay = Replay::default();
    replay.feed(
        &mut tr,
        &db,
        &["CREATE_GAME", "TAG_CHANGE Entity=GameEntity tag=TURN value=7"],
    );
    (tr, db, replay)
}

#[test]
fn plague_revealed_hidden_cast_then_replaced_by_helya() {
    let (mut tr, db, mut p) = setup();
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=11 CardID=TTN_850",
            "tag=CONTROLLER value=1",
            "BLOCK_START BlockType=POWER Entity=11",
            "FULL_ENTITY - Creating ID=91 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "TAG_CHANGE Entity=91 tag=DISPLAYED_CREATOR value=11",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.plagues, 1);
    assert_eq!(s.opp_inserts.active[0].card.name, "疫病（类型未知）");
    p.feed(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=91 CardID=TTN_450t3",
            "tag=ZONE value=DECK",
            "tag=CREATOR value=11",
            "tag=CASTS_WHEN_DRAWN value=1",
            "HIDE_ENTITY - Entity=91 tag=ZONE value=DECK",
            "SHUFFLE_DECK PlayerID=2",
            "FULL_ENTITY - Creating ID=93 CardID=TTN_850e1",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=PLAY",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_deck_count, 1);
    assert_eq!(s.opp_inserts.active[0].card.name, "冰霜疫病");
    assert!(s.opp_inserts.endless);
    p.feed(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=[id=91 zone=DECK player=2] CardID=TTN_450t3",
            "tag=ZONE value=DECK",
            "TAG_CHANGE Entity=91 tag=ZONE value=HAND",
            "BLOCK_START BlockType=TRIGGER Entity=[id=91 zone=DECK player=2] TriggerKeyword=CASTS_WHEN_DRAWN",
            "TAG_CHANGE Entity=91 tag=ZONE value=SETASIDE",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(tr.local_player_id, 1);
    assert!(s.opp_inserts.active.is_empty());
    assert_eq!(s.opp_inserts.history[0].card.name, "冰霜疫病");
    assert!(s.opp_played_cards.is_empty() && s.opponent.originals.is_empty());
    p.feed(
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=TRIGGER Entity=93",
            "FULL_ENTITY - Creating ID=99 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "TAG_CHANGE Entity=99 tag=DISPLAYED_CREATOR value=93",
            "SHUFFLE_DECK PlayerID=2",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.plagues, 1);
    assert_eq!(s.opp_inserts.active[0].card.name, "冰霜疫病");
    assert!(s.opp_inserts.active[0].inferred);
    p.feed(&mut tr, &db, &["CREATE_GAME"]);
    let s = tr.snapshot(&db);
    assert!(!s.opp_inserts.endless && s.opp_inserts.active.is_empty() && s.opp_inserts.history.is_empty());
}

#[test]
fn late_creator_both_sides_same_id_and_no_phantom_insert() {
    let (mut tr, db, mut p) = setup();
    tr.local_player_id = 2;
    tr.mode = GameMode::ArenaMatch;
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=11 CardID=CORE_DAL_060",
            "tag=CONTROLLER value=1",
            "BLOCK_START BlockType=POWER Entity=11",
            "SHUFFLE_DECK PlayerID=2",
            "BLOCK_END",
        ],
    );
    assert!(tr.snapshot(&db).my_inserts.active.is_empty());
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=21 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "TAG_CHANGE Entity=21 tag=DISPLAYED_CREATOR value=11",
            "FULL_ENTITY - Creating ID=22 CardID=",
            "tag=CONTROLLER value=2",
            "tag=CREATOR value=11",
            "tag=ZONE value=DECK",
            "FULL_ENTITY - Creating ID=23 CardID=BOT_511t",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=DECK",
            "FULL_ENTITY - Creating ID=24 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=DECK",
            "SHUFFLE_DECK PlayerID=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!((s.my_deck_count, s.opp_deck_count), (3, 1));
    assert_eq!((s.my_inserts.bombs, s.opp_inserts.bombs), (2, 1));
    assert_eq!(s.my_inserts.active[0].card.total, 2);
    assert_eq!(s.my_deck_remaining[0].name, "炸弹");
    assert!((s.my_deck_remaining[0].draw_prob_pct - 66.6667).abs() < 0.01);
    p.feed(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=21 CardID=BOT_511t",
            "tag=ZONE value=DECK",
            "TAG_CHANGE Entity=21 tag=ZONE value=GRAVEYARD",
            "TAG_CHANGE Entity=21 tag=ZONE value=GRAVEYARD",
            "CHANGE_ENTITY - Updating Entity=22 CardID=WW_372t",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.my_inserts.bombs, 0);
    assert_eq!(s.my_inserts.history.len(), 1);
    assert_eq!(s.my_inserts.history[0].label, "移除");
    assert_eq!(s.my_deck_remaining[0].name, "TNT炸药");
    assert_eq!(s.my_deck_remaining[0].draw_prob_pct, 50.);
}

#[test]
fn original_and_copy_do_not_drift_after_return_transform_draw_and_recruit() {
    let (mut tr, db, mut p) = setup();
    tr.imported_deck_cards.insert("CS2_029".into(), 2);
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=50 CardID=CS2_029",
            "tag=ZONE value=HAND",
            "tag=CONTROLLER value=1",
            "FULL_ENTITY - Creating ID=51 CardID=",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=DECK",
            "FULL_ENTITY - Creating ID=52 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=1",
            "tag=COPIED_FROM_ENTITY_ID value=50",
            "HIDE_ENTITY - Entity=50 tag=ZONE value=DECK",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.my_deck_count, 3);
    assert_eq!(s.my_deck_remaining[0].remaining, 3);
    assert_eq!(s.my_inserts.active.len(), 2);
    p.feed(
        &mut tr,
        &db,
        &[
            "CHANGE_ENTITY - Updating Entity=50 CardID=CS2_033",
            "TAG_CHANGE Entity=50 tag=ZONE value=PLAY",
            "SHOW_ENTITY - Updating Entity=52 CardID=CS2_029",
            "tag=ZONE value=HAND",
            "TAG_CHANGE Entity=52 tag=ZONE value=GRAVEYARD",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.my_deck_remaining[0].remaining, 1);
    assert_eq!(s.my_inserts.history[0].label, "离手");
    assert_eq!(s.my_inserts.history[1].label, "拉出");
    assert!(s.my_played_cards.is_empty());
}

#[test]
fn returned_opponent_card_visible_only_in_deck_and_ordinary_play_is_not_discard() {
    let (mut tr, db, mut p) = setup();
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=12 CardID=CS2_029",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "HIDE_ENTITY - Entity=12 tag=ZONE value=DECK",
            "SHUFFLE_DECK PlayerID=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.active[0].label, "洗回");
    assert_eq!(s.opp_inserts.active[0].card.name, "火球术");
    p.feed(&mut tr, &db, &["TAG_CHANGE Entity=12 tag=ZONE value=HAND"]);
    let s = tr.snapshot(&db);
    assert!(s.opp_inserts.active.is_empty() && s.opp_hand[0].known_id.is_empty());
    p.feed(
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=PLAY Entity=12",
            "SHOW_ENTITY - Updating Entity=12 CardID=CS2_029",
            "tag=ZONE value=GRAVEYARD",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_played_cards[0].name, "火球术");
    assert!(s.opp_inserts.history.is_empty());
}

#[test]
fn opponent_bottom_and_top_clear_only_on_their_shuffle() {
    let (mut tr, db, mut p) = setup();
    p.feed(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=5 CardID=WW_041",
            "tag=CONTROLLER value=2",
            "BLOCK_START BlockType=POWER Entity=5",
            "FULL_ENTITY - Creating ID=15 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "BLOCK_END",
            "FULL_ENTITY - Creating ID=6 CardID=ETC_111",
            "tag=CONTROLLER value=1",
            "BLOCK_START BlockType=TRIGGER Entity=6",
            "FULL_ENTITY - Creating ID=16 CardID=CS2_029",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=DECK",
            "BLOCK_END",
            "SHUFFLE_DECK PlayerID=1",
        ],
    );
    let s = tr.snapshot(&db);
    assert!(s.deck_order.is_empty());
    assert!(s
        .opp_inserts
        .active
        .iter()
        .any(|r| r.card.card_id == "WW_044t" && r.label == "库底" && r.inferred));
    assert!(s
        .opp_inserts
        .active
        .iter()
        .any(|r| r.card.card_id == "CS2_029" && r.label == "库顶"));
    p.feed(&mut tr, &db, &["SHUFFLE_DECK PlayerID=2"]);
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.active.len(), 2);
    assert!(s.opp_inserts.active.iter().all(|r| r.label == "加入"));
}

#[test]
fn partial_log_recovers_only_an_inline_public_source_or_return() {
    let (mut tr, db, mut p) = setup();
    p.feed(&mut tr, &db, &[
        "BLOCK_START BlockType=TRIGGER Entity=[entityName=圣剑扳手 id=33 zone=PLAY zonePos=0 cardId=DAL_063 player=2] EffectIndex=0 Target=0",
        "FULL_ENTITY - Creating ID=70 CardID=", "tag=ZONE value=DECK", "tag=CONTROLLER value=1",
        "BLOCK_END",
        "HIDE_ENTITY - Entity=[entityName=火球术 id=45 zone=HAND zonePos=3 cardId=CS2_029 player=2] tag=ZONE value=DECK",
        "TAG_CHANGE Entity=[entityName=UNKNOWN ENTITY [cardType=INVALID] id=46 zone=HAND zonePos=2 cardId= player=2] tag=ZONE value=DECK",
    ]);
    let s = tr.snapshot(&db);
    assert_eq!(s.my_inserts.bombs, 1);
    assert_eq!(s.opp_deck_count, 2);
    assert!(s.opp_inserts.active.iter().any(|r| r.card.card_id == "CS2_029"));
    assert!(s.opp_inserts.active.iter().any(|r| r.card.card_id.is_empty()));
}

#[test]
fn trade_resets_order_without_adding_a_second_copy_or_play() {
    for keep in [true, false] {
        let (mut tr, db, mut p) = setup();
        tr.keep_trade_order = keep;
        tr.imported_deck_cards.insert("CS2_029".into(), 2);
        p.feed(
            &mut tr,
            &db,
            &[
                "FULL_ENTITY - Creating ID=1 CardID=WORK_031",
                "tag=CONTROLLER value=1",
                "FULL_ENTITY - Creating ID=42 CardID=CS2_024",
                "tag=CONTROLLER value=1",
                "tag=ZONE value=HAND",
                "BLOCK_START BlockType=POWER Entity=1",
                "TAG_CHANGE Entity=42 tag=ZONE value=DECK",
                "BLOCK_END",
                "FULL_ENTITY - Creating ID=43 CardID=CS2_029",
                "tag=CONTROLLER value=1",
                "tag=ZONE value=DECK",
                "FULL_ENTITY - Creating ID=63 CardID=CS2_029",
                "tag=CONTROLLER value=1",
                "tag=ZONE value=HAND",
            ],
        );
        assert_eq!(tr.snapshot(&db).deck_order[0].entity, 42);
        p.feed(
            &mut tr,
            &db,
            &[
                "BLOCK_START BlockType=DECK_ACTION Entity=63",
                "TAG_CHANGE Entity=63 tag=IS_USING_TRADE_OPTION value=1",
                "TAG_CHANGE Entity=63 tag=ZONE value=DECK",
                "BLOCK_START BlockType=POWER Entity=63",
                "SHOW_ENTITY - Updating Entity=43 CardID=CS2_029",
                "tag=ZONE value=HAND",
                "BLOCK_END",
                "TAG_CHANGE Entity=63 tag=IS_USING_TRADE_OPTION value=0",
                "HIDE_ENTITY - Entity=63 tag=ZONE value=DECK",
                "BLOCK_END",
            ],
        );
        let s = tr.snapshot(&db);
        assert_eq!(!s.deck_order.is_empty(), keep);
        assert!(s.my_played_cards.is_empty());
        p.feed(&mut tr, &db, &["SHUFFLE_DECK PlayerID=1"]);
        assert!(tr.snapshot(&db).deck_order.is_empty());
        assert_eq!(
            s.my_inserts.active.iter().filter(|r| r.label == "交易").count(),
            1
        );
        assert_eq!(s.my_deck_count, 2);
        assert_eq!(
            s.my_deck_remaining
                .iter()
                .find(|r| r.card_id == "CS2_029")
                .unwrap()
                .remaining,
            1
        );
    }
}

#[test]
fn several_creators_aggregate_but_hidden_draw_and_mulligan_stay_private() {
    let (mut tr, db, mut p) = setup();
    p.feed(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "FULL_ENTITY - Creating ID=20 CardID=",
            "tag=ZONE value=HAND",
            "tag=CONTROLLER value=2",
            "HIDE_ENTITY - Entity=20 tag=ZONE value=DECK",
        ],
    );
    assert!(tr.snapshot(&db).opp_inserts.active.is_empty());
    p.feed(
        &mut tr,
        &db,
        &[
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
            "FULL_ENTITY - Creating ID=5 CardID=DAL_063",
            "tag=CONTROLLER value=1",
            "FULL_ENTITY - Creating ID=6 CardID=DAL_060",
            "tag=CONTROLLER value=1",
            "FULL_ENTITY - Creating ID=30 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "tag=CREATOR value=5",
            "FULL_ENTITY - Creating ID=31 CardID=BOT_511t",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "tag=CREATOR value=6",
            "SHUFFLE_DECK PlayerID=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.active.len(), 1);
    let r = &s.opp_inserts.active[0];
    assert!(r.inferred && r.card.total == 2);
    assert_eq!(r.source, "DAL_060、DAL_063");
    p.feed(&mut tr, &db, &["TAG_CHANGE Entity=31 tag=ZONE value=HAND"]);
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_inserts.bombs, 1);
    assert!(s.opp_hand[0].known_id.is_empty());
    assert!(s.opp_inserts.history.is_empty());
}

#[test]
#[ignore = "指定含疫病的真实 Power.log，可额外检查海拉补回"]
fn replay_plagues() {
    use std::io::{BufRead, BufReader};
    let db = CardDb::new(Path::new("target/release/data"));
    let mut tr = GameTracker::new(vec![]);
    let mut parser = PowerParser::new();
    let file = std::fs::File::open(std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap()).unwrap();
    let mut replacements = 0;
    let mut sides = [false; 2];
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !parser.parse_line(&line, &mut tr, &db) || !line.contains("SHUFFLE_DECK") {
            continue;
        }
        let s = tr.snapshot(&db);
        for (side, r, n, stats) in [
            ("my", &s.my_inserts, s.my_deck_count, &s.opp_stats),
            ("opp", &s.opp_inserts, s.opp_deck_count, &s.my_stats),
        ] {
            if r.plagues == 0 {
                continue;
            }
            sides[usize::from(side == "opp")] = true;
            let types: Vec<_> = r
                .active
                .iter()
                .map(|a| (&a.card.name, a.card.total, a.inferred))
                .collect();
            println!(
                "{side} turn={} deck={n} plagues={} cumulative={} {types:?}",
                s.display_turn(),
                r.plagues,
                stats.plagues_shuffled
            );
            assert!(r.plagues <= n);
            if r.endless
                && r.active
                    .iter()
                    .any(|a| a.source.contains("海拉") && a.inferred && plague(&a.card.card_id))
            {
                assert!(r
                    .history
                    .iter()
                    .any(|a| a.label == "已施放" && plague(&a.card.card_id)));
                replacements += 1;
            }
        }
    }
    assert!(sides.iter().any(|v| *v));
    if std::env::var_os("HEARTHLEDGER_EXPECT_HELYA").is_some() {
        assert!(replacements > 0);
    }
}
