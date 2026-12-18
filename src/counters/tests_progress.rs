use crate::{carddb::CardDb, gamestate::GameTracker, match_info::Options, parser::power::PowerParser};
use std::path::Path;
#[derive(Default)]
struct Feed(PowerParser);
impl Feed {
    fn send(&mut self, tr: &mut GameTracker, db: &CardDb, lines: &[&str]) {
        for l in lines {
            self.0
                .parse_line(&format!("GameState.DebugPrintPower() - {l}"), tr, db);
        }
    }
}
fn setup() -> (Feed, GameTracker, CardDb) {
    let (mut p, mut tr, db) = (
        Feed::default(),
        GameTracker::new(vec![]),
        CardDb::new(Path::new("target/test-fixtures")),
    );
    p.send(
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "Player EntityID=2 PlayerID=1",
            "tag=CURRENT_PLAYER value=1",
            "tag=HERO_ENTITY value=4",
            "Player EntityID=3 PlayerID=2",
            "tag=HERO_ENTITY value=5",
            "FULL_ENTITY - Creating ID=4 CardID=HERO_11",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=PLAY",
            "FULL_ENTITY - Creating ID=5 CardID=HERO_11",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
        ],
    );
    (p, tr, db)
}

#[test]
fn rune_requirements_take_max_per_color_and_exclude_created_and_transformed() {
    let (mut p, mut tr, db) = setup();
    p.send(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=10 CardID=A",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=DECK",
            "tag=COST_BLOOD value=1",
            "FULL_ENTITY - Creating ID=11 CardID=B",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "tag=COST_FROST value=2",
            "FULL_ENTITY - Creating ID=12 CardID=C",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "tag=COST_FROST value=1",
            "FULL_ENTITY - Creating ID=13 CardID=D",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=DECK",
            "tag=COST_UNHOLY value=1",
            "FULL_ENTITY - Creating ID=14 CardID=E",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "tag=COST_BLOOD value=3",
            "tag=CREATOR value=40",
            "FULL_ENTITY - Creating ID=15 CardID=F",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=2",
            "CHANGE_ENTITY - Updating Entity=15 CardID=G",
            "tag=COST_BLOOD value=3",
            "FULL_ENTITY - Creating ID=16 CardID=",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=DECK",
            "tag=COST_BLOOD value=3",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.my_stats.progress.rune_label, "血？？");
    assert_eq!(s.opp_stats.progress.rune_label, "冰冰邪");
    p.send(&mut tr, &db, &["TAG_CHANGE Entity=12 tag=COST_UNHOLY value=2"]);
    assert_eq!(tr.snapshot(&db).opp_stats.progress.rune_label, "需求冲突");
    tr.mode = crate::gamestate::GameMode::ArenaMatch;
    assert_eq!(tr.snapshot(&db).opp_stats.progress.rune_label, "冰冰邪邪");
}

#[test]
fn graveyard_follows_the_entity_but_deaths_are_cumulative() {
    let (mut p, mut tr, db) = setup();
    p.send(
        &mut tr,
        &db,
        &[
            "TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            "FULL_ENTITY - Creating ID=20 CardID=SW_075",
            "tag=CARDTYPE value=MINION",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "TAG_CHANGE Entity=20 tag=ZONE value=GRAVEYARD",
            "TAG_CHANGE Entity=20 tag=ZONE value=GRAVEYARD",
            "FULL_ENTITY - Creating ID=21 CardID=SW_075",
            "tag=CARDTYPE value=MINION",
            "tag=CONTROLLER value=2",
            "tag=CREATOR value=22",
            "tag=ZONE value=GRAVEYARD",
            "FULL_ENTITY - Creating ID=22 CardID=CS2_029",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=GRAVEYARD",
            "FULL_ENTITY - Creating ID=23 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=GRAVEYARD",
            "FULL_ENTITY - Creating ID=24 CardID=TTN_850e1",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=GRAVEYARD",
        ],
    );
    let mut s = tr.snapshot(&db);
    s.table.options.graveyard = true;
    assert_eq!(s.graveyard(true).len(), 2);
    assert_eq!(s.graveyard(false).len(), 1);
    assert_eq!(s.opp_stats.progress.boars, 1);
    s.apply_options(&Options {
        graveyard: true,
        hide_grave_generated: true,
        ..Default::default()
    });
    assert_eq!(s.graveyard(true).len(), 1);
    p.send(&mut tr, &db, &["TAG_CHANGE Entity=20 tag=ZONE value=PLAY"]);
    assert_eq!(tr.snapshot(&db).opp_graveyard.len(), 1);
    p.send(&mut tr, &db, &["TAG_CHANGE Entity=20 tag=ZONE value=GRAVEYARD"]);
    assert_eq!(tr.snapshot(&db).opp_stats.progress.boars, 2);
    p.send(&mut tr, &db, &["CREATE_GAME"]);
    assert!(tr.snapshot(&db).opp_graveyard.is_empty());
    assert_eq!(tr.snapshot(&db).opp_stats.progress.boars, 0);
}

#[test]
fn streak_counts_turns_not_cards_and_tags_do_not_double_count() {
    let (mut p, mut tr, db) = setup();
    p.send(
        &mut tr,
        &db,
        &[
            "TAG_CHANGE Entity=GameEntity tag=TURN value=1",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "FULL_ENTITY - Creating ID=31 CardID=CS2_033",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=31",
            "BLOCK_END",
            "BLOCK_START BlockType=PLAY Entity=31",
            "BLOCK_END",
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_DRAWN_THIS_TURN value=2",
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_DRAWN_THIS_TURN value=2",
            "TAG_CHANGE Entity=2 tag=CORPSES_SPENT_THIS_GAME value=3",
            "TAG_CHANGE Entity=2 tag=CORPSES_SPENT_THIS_GAME value=3",
            "TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_DRAWN_THIS_TURN value=0",
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_DRAWN_THIS_TURN value=1",
            "BLOCK_START BlockType=PLAY Entity=31",
            "BLOCK_END",
        ],
    );
    let c = tr.snapshot(&db).my_stats.progress;
    assert_eq!(
        (c.elementals, c.elemental_streak, c.drawn, c.corpses_spent),
        (3, 2, 3, 3)
    );
    for turn in [5, 7] {
        p.send(
            &mut tr,
            &db,
            &[
                &format!("TAG_CHANGE Entity=GameEntity tag=TURN value={turn}"),
                "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
                "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            ],
        );
    }
    assert_eq!(tr.snapshot(&db).my_stats.progress.elemental_streak, 0);
}

#[test]
fn late_show_summons_control_and_repeated_zone_changes() {
    let (mut p, mut tr, db) = setup();
    p.send(
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=50 CardID=",
            "tag=CARDTYPE value=MINION",
            "tag=ZONE value=PLAY",
            "tag=CONTROLLER value=2",
            "SHOW_ENTITY - Updating Entity=50 CardID=TTN_401",
            "tag=ZONE value=PLAY",
            "tag=CONTROLLER value=1",
            "SHOW_ENTITY - Updating Entity=50 CardID=TTN_401",
            "FULL_ENTITY - Creating ID=51 CardID=TTN_900t",
            "tag=CARDTYPE value=MINION",
            "tag=ZONE value=PLAY",
            "tag=CONTROLLER value=1",
            "TAG_CHANGE Entity=51 tag=ZONE value=GRAVEYARD",
            "TAG_CHANGE Entity=51 tag=ZONE value=PLAY",
            "FULL_ENTITY - Creating ID=52 CardID=CORE_REV_834",
            "tag=CARDTYPE value=SPELL",
            "tag=ZONE value=HAND",
            "tag=CONTROLLER value=2",
            "BLOCK_START BlockType=PLAY Entity=52",
            "BLOCK_END",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_stats.progress.automatons, 1);
    assert_eq!(s.my_stats.progress.automatons, 0);
    assert_eq!(s.my_stats.progress.earthen, 2);
    assert_eq!(s.opp_stats.progress.relics, 1);
}
