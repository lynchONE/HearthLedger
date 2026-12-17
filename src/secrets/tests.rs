use crate::{carddb::CardDb, gamestate::GameTracker, parser::power::PowerParser};
use std::path::Path;

#[test]
#[ignore = "指定出现对方暗置并揭示奥秘的 Power.log，核对揭示前候选"]
fn replay_secret_reveals() {
    use std::io::{BufRead, BufReader};
    let db = CardDb::new(Path::new("target/release/data"));
    let (mut tr, mut p) = (GameTracker::new(vec![]), PowerParser::new());
    let file = std::fs::File::open(std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap()).unwrap();
    let mut verified = 0;
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if line.contains("GameState.DebugPrintPower") && line.contains("SHOW_ENTITY") {
            if let Some(id) = crate::parser::power::extract_entity_id(&line) {
                if let Some(secret) = tr.secret_candidates.get(&id) {
                    if let Some(card) = line
                        .rsplit_once("CardID=")
                        .and_then(|(_, id)| db.get_by_id(id.trim()))
                        .filter(|c| c.has_mechanic("SECRET"))
                    {
                        assert!(
                            secret.possible_names.contains(&card.name),
                            "{} · {} · {:?}",
                            card.id,
                            secret.class_id,
                            secret.possible_names
                        );
                        verified += 1;
                    }
                }
            }
        }
        p.parse_line(&line, &mut tr, &db);
    }
    println!("verified={verified}");
    assert!(verified > 0);
}

fn feed(p: &mut PowerParser, tr: &mut GameTracker, db: &CardDb, lines: &[&str]) {
    for l in lines {
        p.parse_line(&format!("GameState.DebugPrintPower() - {l}"), tr, db);
    }
}
fn game(candidates: &[&str]) -> (PowerParser, GameTracker, CardDb) {
    let (mut p, mut tr, db) = (
        PowerParser::new(),
        GameTracker::new(vec![]),
        CardDb::new(Path::new("target/test-fixtures")),
    );
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "CREATE_GAME",
            "Player EntityID=2 PlayerID=1",
            "tag=CURRENT_PLAYER value=1",
            "tag=RESOURCES value=3",
            "Player EntityID=3 PlayerID=2",
            "TAG_CHANGE Entity=GameEntity tag=TURN value=5",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
            "FULL_ENTITY - Creating ID=40 CardID=",
            "tag=ZONE value=SECRET",
            "tag=CONTROLLER value=2",
            "tag=CLASS value=MAGE",
            "tag=SECRET value=1",
        ],
    );
    tr.secret_candidates.get_mut(&40).unwrap().possible_names =
        candidates.iter().map(|s| s.to_string()).collect();
    (p, tr, db)
}

#[test]
fn simultaneous_secret_and_cancellation_prevent_premature_exclusion() {
    let (mut p, mut tr, db) = game(&["法术反制", "扰咒术", "镜像实体"]);
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=41 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=SECRET",
            "FULL_ENTITY - Creating ID=51 CardID=CS2_029",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=51 Target=0",
        ],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names.len(), 3);
    feed(
        &mut p,
        &mut tr,
        &db,
        &["TAG_CHANGE Entity=41 tag=ZONE value=GRAVEYARD", "BLOCK_END"],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names.len(), 3);
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=PLAY Entity=51 Target=0",
            "BLOCK_END",
            "TAG_CHANGE Entity=40 tag=ZONE value=SECRET",
        ],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names, ["扰咒术", "镜像实体"]);
}
#[test]
fn draw_play_power_mana_turn_and_damage() {
    let (mut p, mut tr, db) = game(&[
        "蕉猾诡计",
        "否决动议",
        "捕鼠陷阱",
        "隐秘的智慧",
        "毒镖陷阱",
        "双面生意",
        "闪避",
        "非公平游戏",
        "抄袭",
        "暗藏深意",
        "伪证",
    ]);
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_DRAWN_THIS_TURN value=2",
            "TAG_CHANGE Entity=2 tag=NUM_CARDS_PLAYED_THIS_TURN value=3",
            "TAG_CHANGE Entity=2 tag=NUM_TIMES_HERO_POWER_USED_THIS_GAME value=1",
            "TAG_CHANGE Entity=2 tag=RESOURCES_USED value=3",
            "FULL_ENTITY - Creating ID=60 CardID=HERO_08",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "TAG_CHANGE Entity=60 tag=DAMAGE value=1",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_CLEANUP",
            "TAG_CHANGE Entity=2 tag=CURRENT_PLAYER value=0",
            "TAG_CHANGE Entity=3 tag=CURRENT_PLAYER value=1",
            "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START",
        ],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names, ["非公平游戏"]);
}
#[test]
fn full_board_and_surviving_death_condition() {
    let (mut p, mut tr, db) = game(&["镜像实体", "爆炸符文", "复制", "复仇", "救赎", "寒冰护体", "蒸发"]);
    for id in 80..87 {
        feed(
            &mut p,
            &mut tr,
            &db,
            &[
                &format!("FULL_ENTITY - Creating ID={id} CardID=CS2_033"),
                "tag=CONTROLLER value=2",
                "tag=ZONE value=PLAY",
            ],
        );
    }
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=90 CardID=CS2_033",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=90",
            "BLOCK_END",
            "FULL_ENTITY - Creating ID=60 CardID=HERO_08",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "BLOCK_START BlockType=ATTACK Entity=90 Target=[id=60 zone=PLAY]",
            "BLOCK_END",
            "TAG_CHANGE Entity=80 tag=ZONE value=GRAVEYARD",
        ],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names, ["镜像实体"]);
}

#[test]
fn special_cases_require_actual_damage_a_survivor_and_a_play() {
    let (mut p, mut tr, db) = game(&["清算", "失时往生", "军备宝箱", "误导", "寒冰屏障"]);
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=60 CardID=CS2_033",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=61 CardID=CS2_033",
            "tag=CONTROLLER value=1",
            "tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=62 CardID=HERO_08",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=PLAY",
            "BLOCK_START BlockType=PLAY Entity=61",
            "TAG_CHANGE Entity=61 tag=ZONE value=PLAY",
            "BLOCK_END",
            "BLOCK_START BlockType=ATTACK Entity=61 Target=62",
            "TAG_CHANGE Entity=62 tag=LAST_AFFECTED_BY value=61",
            "TAG_CHANGE Entity=62 tag=DAMAGE value=2",
            "BLOCK_END",
        ],
    );
    assert_eq!(
        tr.secret_candidates[&40].possible_names,
        ["清算", "失时往生", "寒冰屏障"]
    );
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "BLOCK_START BlockType=ATTACK Entity=61 Target=62",
            "TAG_CHANGE Entity=62 tag=LAST_AFFECTED_BY value=61",
            "TAG_CHANGE Entity=62 tag=DAMAGE value=5",
            "BLOCK_END",
            "BLOCK_START BlockType=PLAY Entity=60",
            "TAG_CHANGE Entity=60 tag=ZONE value=PLAY",
            "BLOCK_END",
            "TAG_CHANGE Entity=GameEntity tag=TURN value=6",
            "TAG_CHANGE Entity=60 tag=ZONE value=GRAVEYARD",
        ],
    );
    assert_eq!(tr.secret_candidates[&40].possible_names, ["寒冰屏障"]);
    feed(
        &mut p,
        &mut tr,
        &db,
        &["SHOW_ENTITY - Updating Entity=40 CardID=EX1_287"],
    );
    assert_eq!(tr.snapshot(&db).opp_secrets[0].possible_names, ["法术反制"]);
}

#[test]
fn objectives_never_pollute_secrets_even_if_the_zone_precedes_tags() {
    let (mut p, mut tr, db) = game(&["镜像实体"]);
    feed(
        &mut p,
        &mut tr,
        &db,
        &[
            "FULL_ENTITY - Creating ID=62 CardID=END_011",
            "tag=ZONE value=SECRET",
            "tag=CONTROLLER value=2",
            "tag=OBJECTIVE value=1",
            "tag=QUEST_PROGRESS_TOTAL value=3",
            "TAG_CHANGE Entity=62 tag=QUEST_PROGRESS value=2",
        ],
    );
    let s = tr.snapshot(&db);
    assert_eq!(s.opp_secrets.len(), 1);
    assert_eq!(s.table.left[0].stat, "2/3");
    assert_eq!(s.table.left[0].card.card_id, "END_011");
    assert_eq!(s.table.left.len(), 1);
}
