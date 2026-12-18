use super::*;
use crate::{carddb::CardDb, parser::power::PowerParser};
use std::path::Path;

fn replay(lines: &[&str]) -> GameSnapshot {
    let (mut tr, mut p, db) = (
        GameTracker::new(vec![]),
        PowerParser::new(),
        CardDb::new(Path::new("target/test-fixtures")),
    );
    for l in lines {
        p.parse_line(&format!("GameState.DebugPrintPower() - {l}"), &mut tr, &db);
    }
    tr.snapshot(&db)
}

#[test]
fn clock_mana_and_cross_board_order() {
    assert_eq!(age(86388, 17), 29);
    assert_eq!(age(125, 122), 0);
    let s = replay(&[
        "CREATE_GAME",
        "Player EntityID=2 PlayerID=1",
        "tag=CURRENT_PLAYER value=1",
        "tag=RESOURCES value=6",
        "tag=RESOURCES_USED value=2",
        "tag=OVERLOAD_LOCKED value=2",
        "TAG_CHANGE Entity=GameEntity tag=TURN value=11",
        "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
        "FULL_ENTITY - Creating ID=42 CardID=CS2_033",
        "tag=CONTROLLER value=1",
        "tag=ZONE value=PLAY",
        "FULL_ENTITY - Creating ID=40 CardID=CS2_033",
        "tag=CONTROLLER value=2",
        "tag=ZONE value=PLAY",
        "tag=DAMAGE value=2",
        "TAG_CHANGE Entity=42 tag=ZONE value=HAND",
        "TAG_CHANGE Entity=42 tag=ZONE value=PLAY",
        "TAG_CHANGE Entity=40 tag=ZONE value=PLAY",
        "FULL_ENTITY - Creating ID=50 CardID=DAL_063",
        "tag=CARDTYPE value=WEAPON",
        "tag=CONTROLLER value=2",
        "tag=ZONE value=PLAY",
        "tag=ATK value=3",
        "tag=DURABILITY value=2",
        "tag=DAMAGE value=1",
        "FULL_ENTITY - Creating ID=67 CardID=HERO_08bp",
        "tag=ZONE value=PLAY",
        "tag=CONTROLLER value=1",
        "tag=EXHAUSTED value=1",
    ]);
    assert_eq!(s.my_mana, 4);
    assert!(s.clock_text(false).starts_with("我方 00:"));
    assert_eq!(s.table.left[0].sequence, 1);
    assert_eq!(s.table.right[0].sequence, 2);
    assert_eq!(s.table.left[1].sequence, 3);
    assert_eq!(s.table.left[0].stat, "3/4");
    assert_eq!(s.table.left[1].stat, "3/1");
    assert_eq!(s.table.right[1].stat, "已用");
}

#[test]
fn player_effects_follow_the_target_only_while_in_play() {
    let db = CardDb::new(Path::new("target/test-fixtures"));
    let (mut tr, mut p) = (GameTracker::new(vec![]), PowerParser::new());
    let mut send = |tr: &mut GameTracker, lines: &[&str]| {
        for line in lines {
            p.parse_line(&format!("GameState.DebugPrintPower() - {line}"), tr, &db);
        }
    };
    send(
        &mut tr,
        &[
            "CREATE_GAME",
            "Player EntityID=2 PlayerID=1",
            "Player EntityID=3 PlayerID=2",
            "SHOW_ENTITY - Updating Entity=93 CardID=TTN_850e1",
            "tag=CONTROLLER value=1",
            "tag=ATTACHED value=3",
            "tag=ZONE value=SETASIDE",
        ],
    );
    assert!(tr.snapshot(&db).field(true).is_empty());
    send(
        &mut tr,
        &[
            "TAG_CHANGE Entity=93 tag=ZONE value=PLAY",
            "TAG_CHANGE Entity=93 tag=ZONE value=PLAY",
        ],
    );
    let mut s = tr.snapshot(&db);
    s.table.options.board = true;
    assert_eq!(s.field(true).len(), 1);
    assert_eq!(s.field(true)[0].stat, "本局");
    assert!(s.field(false).is_empty());
    send(&mut tr, &["TAG_CHANGE Entity=93 tag=ZONE value=GRAVEYARD"]);
    let s = tr.snapshot(&db);
    assert!(s.raw_field(true).is_empty() && s.my_graveyard.is_empty());
}

#[test]
fn late_burn_meta_matches_only_the_removed_entity() {
    let s = replay(&[
        "CREATE_GAME",
        "TAG_CHANGE Entity=GameEntity tag=TURN value=7",
        "FULL_ENTITY - Creating ID=42 CardID=CS2_033",
        "tag=CONTROLLER value=1",
        "tag=ZONE value=DECK",
        "FULL_ENTITY - Creating ID=43 CardID=CS2_029",
        "tag=CONTROLLER value=1",
        "tag=ZONE value=DECK",
        "SHOW_ENTITY - Updating Entity=42 CardID=CS2_033",
        "tag=ZONE value=GRAVEYARD",
        "TAG_CHANGE Entity=43 tag=ZONE value=GRAVEYARD",
        "META_DATA - Meta=BURNED_CARD Data=0 InfoCount=1",
        "Info[0] = [entityName=UNKNOWN ENTITY [cardType=INVALID] id=42 zone=DECK zonePos=0 cardId= player=1]",
        "META_DATA - Meta=TARGET Data=0 InfoCount=1",
        "Info[0] = 43",
        "FULL_ENTITY - Creating ID=44 CardID=CS2_024",
        "tag=CONTROLLER value=2",
        "tag=ZONE value=HAND",
        "TAG_CHANGE Entity=44 tag=ZONE value=GRAVEYARD",
        "TAG_CHANGE Entity=44 tag=DISCARDED value=1",
    ]);
    assert_eq!(s.my_inserts.history.len(), 2);
    assert_eq!(s.my_inserts.history[0].label, "移除");
    assert_eq!(s.my_inserts.history[1].label, "爆牌");
    assert_eq!(s.opp_inserts.history[0].label, "弃牌");
}

#[test]
fn original_and_generated_plays_have_distinct_rows_and_options() {
    let mut s = replay(&[
        "CREATE_GAME",
        "TAG_CHANGE Entity=GameEntity tag=TURN value=5",
        "FULL_ENTITY - Creating ID=42 CardID=CS2_029",
        "tag=CONTROLLER value=1",
        "tag=ZONE value=HAND",
        "BLOCK_START BlockType=PLAY Entity=42",
        "BLOCK_END",
        "FULL_ENTITY - Creating ID=43 CardID=CS2_029",
        "tag=CONTROLLER value=1",
        "tag=ZONE value=HAND",
        "tag=CREATOR value=10",
        "BLOCK_START BlockType=PLAY Entity=43",
        "BLOCK_END",
    ]);
    assert_eq!(s.my_played_cards.len(), 2);
    assert!(s.my_played_cards[0].created);
    s.opp_name = "opponent".into();
    s.apply_options(&Options {
        privacy: true,
        hide_generated: true,
        ..Default::default()
    });
    assert_eq!(s.my_played_cards.len(), 1);
    assert!(s.opp_name.is_empty());
}

#[test]
#[ignore = "使用本机 Power.log 回放公开场面、爆牌与持续效果"]
fn replay_table() {
    use std::io::{BufRead, BufReader};
    let db = CardDb::new(Path::new("target/release/data"));
    let (mut tr, mut p) = (GameTracker::new(vec![]), PowerParser::new());
    let f = std::fs::File::open(std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap()).unwrap();
    let (mut turns, mut burns, mut objectives, mut secrets) = (0, 0, 0, 0);
    let (mut graves, mut active, mut rune_turns, mut spent) = (0, 0, 0, 0);
    for line in BufReader::new(f).lines().map_while(Result::ok) {
        if !p.parse_line(&line, &mut tr, &db) || !line.contains("tag=STEP value=MAIN_ACTION") {
            continue;
        }
        let s = tr.snapshot(&db);
        if !s.in_match() {
            continue;
        }
        turns += 1;
        for left in [true, false] {
            let rows = s.graveyard(left);
            graves += usize::from(!rows.is_empty());
            assert!(rows
                .iter()
                .all(|c| !c.card_id.is_empty() && c.total > 0 && c.card_type != "ENCHANTMENT"));
            active += usize::from(s.field(left).iter().any(|r| r.kind == "附加"));
            let p = if left {
                &s.opp_stats.progress
            } else {
                &s.my_stats.progress
            };
            rune_turns += usize::from(!p.rune_label.is_empty() && p.runes != [0; 3]);
            spent = spent.max(p.corpses_spent);
        }
        assert!(s.table.clock.game.is_some() && s.table.clock.turn.is_some());
        assert!(s
            .opp_secrets
            .iter()
            .all(|c| !tr.entities[&c.entity_id].entry.objective));
        let rows = s.table.left.iter().chain(&s.table.right);
        objectives += usize::from(rows.clone().any(|r| r.kind == "效果"));
        secrets += usize::from(!s.opp_secrets.is_empty());
        burns += usize::from(
            s.opp_inserts
                .history
                .iter()
                .chain(&s.my_inserts.history)
                .any(|r| r.label == "爆牌"),
        );
    }
    println!("turns={turns} turns_with_burn_history={burns} turns_with_effects={objectives} turns_with_secrets={secrets}");
    println!("side_graves={graves} side_effects={active} side_runes={rune_turns} max_corpses_spent={spent}");
    assert!(turns > 0);
}
