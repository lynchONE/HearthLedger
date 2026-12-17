use super::*;
use crate::parser::power::PowerParser;
use std::path::Path;

fn replay(tr: &mut GameTracker, db: &CardDb, lines: &[&str]) {
    let mut parser = PowerParser::new();
    for line in lines {
        parser.parse_line(&format!("GameState.DebugPrintPower() - {line}"), tr, db);
    }
}
#[test]
fn mulligan_move_creator_reveal_bounce_repeat_and_reset() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    replay(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "FULL_ENTITY - Creating ID=37 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "TAG_CHANGE Entity=37 tag=ZONE value=HAND",
            "TAG_CHANGE Entity=37 tag=ZONE_POSITION value=1",
            "TAG_CHANGE Entity=GameEntity tag=TURN value=4",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
            "FULL_ENTITY - Creating ID=126 CardID=EX1_559",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "FULL_ENTITY - Creating ID=127 CardID=",
            "tag=ZONE value=SETASIDE",
            "tag=CONTROLLER value=2",
            "TAG_CHANGE Entity=127 tag=DISPLAYED_CREATOR value=126",
            "TAG_CHANGE Entity=127 tag=ZONE value=HAND",
            "TAG_CHANGE Entity=127 tag=ZONE_POSITION value=8",
            "TAG_CHANGE Entity=127 tag=ZONE_POSITION value=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opponent_slots(), 2);
    assert!(s.opp_hand[0].clue.replaced);
    assert_eq!(s.opp_hand[1].known_id, "CS2_029");
    assert_eq!(s.opp_hand[1].age(), "2");
    assert_eq!(s.opp_hand[1].clue.source_id, "EX1_559");
    replay(
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=PLAY Entity=37",
            "SHOW_ENTITY - Updating Entity=37 CardID=CS2_033",
            "tag=ZONE value=PLAY",
            "BLOCK_END",
            "TAG_CHANGE Entity=37 tag=ZONE value=HAND",
            "TAG_CHANGE Entity=37 tag=COST value=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_hand[0].symbol(), "回");
    assert!(s.opp_hand[0].clue.changes.contains("→ 2"));
    replay(
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=PLAY Entity=37",
            "TAG_CHANGE Entity=37 tag=ZONE value=PLAY",
            "BLOCK_END",
            "BLOCK_START BlockType=PLAY Entity=127",
            "SHOW_ENTITY - Updating Entity=127 CardID=CS2_029",
            "tag=ZONE value=GRAVEYARD",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_played_cards.len(), 2);
    assert!(s.opp_played_cards[0].created);
    assert_eq!(s.opp_played_cards[1].total, 2);
    assert_eq!(s.opponent.originals, ["CS2_033"]);
    tr.reset_match();
    assert!(tr.snapshot(&db).opp_played_cards.is_empty());
}

#[test]
fn copy_resolves_then_transform_and_shuffle_clear_identity() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    replay(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "FULL_ENTITY - Creating ID=20 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=21 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "tag=COPIED_FROM_ENTITY_ID value=20",
        ],
    );
    assert!(tr.snapshot(&db).opp_hand[1].known_id.is_empty());
    replay(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=20 CardID=CS2_029",
            "tag=ZONE value=GRAVEYARD",
        ],
    );
    assert_eq!(tr.snapshot(&db).opp_hand[0].known_id, "CS2_029");
    replay(
        &mut tr,
        &db,
        &["CHANGE_ENTITY - Updating Entity=21 CardID=", "tag=FORGED value=1"],
    );
    let hand = tr.snapshot(&db).opp_hand.pop().unwrap();
    assert!(hand.known_id.is_empty() && hand.clue.forged);
    replay(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=21 CardID=CS2_033",
            "HIDE_ENTITY - Entity=21 tag=ZONE value=DECK",
            "TAG_CHANGE Entity=21 tag=ZONE value=HAND",
        ],
    );
    assert!(tr.snapshot(&db).opp_hand[0].known_id.is_empty());
}

#[test]
fn tutor_effect_is_scoped_to_its_block() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    replay(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "TAG_CHANGE Entity=GameEntity tag=TURN value=5",
            "FULL_ENTITY - Creating ID=30 CardID=TEST_TUTOR",
            "FULL_ENTITY - Creating ID=31 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=DECK",
            "FULL_ENTITY - Creating ID=32 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=DECK",
        ],
    );
    tr.entities.get_mut(&30).unwrap().text = "战吼：抽一张野兽牌。".into();
    replay(
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=POWER Entity=30",
            "TAG_CHANGE Entity=31 tag=ZONE value=HAND",
            "BLOCK_END",
            "TAG_CHANGE Entity=32 tag=ZONE value=HAND",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_hand[0].symbol(), "兽");
    assert!(!s.opp_hand[0].is_created);
    assert_eq!(s.opp_hand[1].symbol(), "?");
    assert!(s.opp_hand.iter().all(|c| c.known_id.is_empty()));
}

#[test]
fn chained_copies_stop_on_conflict_transform_or_shuffle() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    replay(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "FULL_ENTITY - Creating ID=20 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=21 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "tag=COPIED_FROM_ENTITY_ID value=20",
            "FULL_ENTITY - Creating ID=22 CardID=CS2_029",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=GRAVEYARD",
            "tag=COPIED_FROM_ENTITY_ID value=21",
            "TAG_CHANGE Entity=20 tag=COPIED_FROM_ENTITY_ID value=22",
        ],
    );
    let read = |tr: &GameTracker| hand_card(&tr.entities[&20], tr, &db).known_id;
    assert_eq!(read(&tr), "CS2_029");
    replay(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=23 CardID=CS2_033",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "tag=COPIED_FROM_ENTITY_ID value=21",
        ],
    );
    assert!(read(&tr).is_empty());
    replay(
        &mut tr,
        &db,
        &[
            "HIDE_ENTITY - Entity=23 tag=ZONE value=DECK",
            "TAG_CHANGE Entity=20 tag=COPIED_FROM_ENTITY_ID value=0",
        ],
    );
    assert_eq!(read(&tr), "CS2_029");
    replay(
        &mut tr,
        &db,
        &[
            "SHOW_ENTITY - Updating Entity=21 CardID=CS2_029",
            "CHANGE_ENTITY - Updating Entity=21 CardID=CS2_033",
            "CHANGE_ENTITY - Updating Entity=21 CardID=",
        ],
    );
    assert!(read(&tr).is_empty());
    let clue = hand_card(&tr.entities[&21], &tr, &db).clue;
    assert!(clue.changes.contains("火球术 → 水元素 → 未知"));
}

#[test]
fn attack_type_does_not_remove_unrelated_secrets() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let mut tr = GameTracker::new(vec![]);
    replay(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=10 CardID=",
            "tag=CONTROLLER value=2",
            "tag=CLASS value=HUNTER",
            "tag=ZONE value=SECRET",
        ],
    );
    tr.secret_candidates.get_mut(&10).unwrap().possible_names =
        ["爆炸陷阱", "冰冻陷阱", "毒蛇陷阱"].map(String::from).to_vec();
    replay(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=30 CardID=",
            "tag=CONTROLLER value=1",
            "tag=CARDTYPE value=HERO",
            "FULL_ENTITY - Creating ID=40 CardID=",
            "tag=CONTROLLER value=2",
            "tag=CARDTYPE value=MINION",
            "BLOCK_START BlockType=ATTACK Entity=30 Target=[id=40 zone=PLAY player=2]",
            "BLOCK_END",
        ],
    );
    assert_eq!(tr.secret_candidates[&10].possible_names, ["爆炸陷阱", "冰冻陷阱"]);
}

#[test]
#[ignore = "指定本机 Power.log 回放并检查暗影塑形的实际生成记录"]
fn real_power() {
    use std::io::BufRead;
    let db = CardDb::new(Path::new("target/release/data"));
    let mut tr = GameTracker::new(vec![]);
    let mut parser = PowerParser::new();
    let mut slots = vec![];
    let mut played = false;
    let mut coin = false;
    let file = std::fs::File::open(std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap()).unwrap();
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        if !parser.parse_line(&line, &mut tr, &db) {
            continue;
        }
        if line.contains("tag=STEP value=MAIN_ACTION") {
            let s = tr.snapshot(&db);
            coin |= s.opp_hand.iter().any(|c| c.is_coin);
            assert_eq!(s.opponent_slots(), s.opp_hand.len());
            eprintln!(
                "turn {} {} hand {}/{} originals {} played {}",
                s.turn,
                s.opp_class,
                s.opponent_slots(),
                s.opp_hand.len(),
                s.opponent.originals.len(),
                s.opp_played_cards.len()
            );
        }
        if line.contains("ZONE_POSITION") && line.contains("127") {
            let s = tr.snapshot(&db);
            if let Some(h) = s.opp_hand.iter().find(|h| {
                h.entity_id == 127 && h.clue.source_id == "BE_114" && h.zone_pos > 0 && h.known_id.is_empty()
            }) {
                assert!(h.clue.rule.contains("随从"));
                assert!(h.clue.changes.contains("减 2"));
                if slots.last() != Some(&h.zone_pos) {
                    slots.push(h.zone_pos);
                }
            }
        }
        if line.contains("CardID=BE_572") {
            played |= tr
                .snapshot(&db)
                .opp_played_cards
                .iter()
                .any(|c| c.created && c.card_id == "BE_572");
        }
    }
    assert!(slots.starts_with(&[8, 7]), "{slots:?}");
    assert!(played && coin, "played={played}, coin={coin}");
}
