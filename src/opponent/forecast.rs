//! 只下载选牌或套牌汇总，按职业和赛制在本地匹配。所有百分比都描述样本。
use super::{row, DeckCardView, GameSnapshot};
use crate::{
    ai::picks::PickStats,
    carddb::{class_cn, Card, CardDb},
    gamestate::GameMode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
    time::Duration,
};

#[derive(Default, Debug, Clone, Serialize)]
pub struct Prediction {
    pub title: String,
    pub detail: String,
    pub rows: Vec<DeckCardView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pool {
    Arena(bool, String),
    Ladder(&'static str, String),
}
impl Pool {
    pub fn for_game(s: &GameSnapshot) -> Option<Self> {
        if s.is_demo || s.opp_class == "NEUTRAL" || class_cn(&s.opp_class) == "未知职业" {
            return None;
        }
        let hero = s.opp_class.clone();
        match s.mode {
            GameMode::ArenaMatch => Some(Self::Arena(s.opponent.underground, hero)),
            GameMode::Constructed if s.opponent.ranked => match s.opponent.format.as_str() {
                "FT_STANDARD" => Some(Self::Ladder("standard", hero)),
                "FT_WILD" => Some(Self::Ladder("wild", hero)),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn load(&self, root: &Path, db: &CardDb) -> Model {
        match self {
            Self::Arena(under, hero) => {
                let stats = PickStats::fetch(&root.to_string_lossy(), *under, hero, false);
                let mut hot = stats.popular(db);
                hot.retain(|(c, _)| c.collectible && c.matches_class(hero) && c.rarity != "LEGENDARY");
                let teams = read_teams(root, hero, db);
                Model::Arena { hot, teams }
            }
            Self::Ladder(fmt, hero) => Model::Ladder(load_decks(root, fmt, hero).unwrap_or_default()),
        }
    }
}
pub enum Model {
    Arena {
        hot: Vec<(Card, f32)>,
        teams: Vec<Vec<Card>>,
    },
    Ladder(Vec<Deck>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    last_updated: DateTime<Utc>,
    format: String,
    rank_bracket: String,
    time_period: String,
    deck_stats: Vec<Sample>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    player_class: String,
    total_games: u32,
    archetype_name: Option<String>,
    archetype_core_cards: Option<Vec<String>>,
    card_variations: Option<Changes>,
}
#[derive(Deserialize)]
struct Changes {
    added: Vec<String>,
    removed: Vec<String>,
}
pub struct Deck {
    games: u32,
    name: String,
    cards: Vec<String>,
}

pub(super) fn base(id: &str) -> &str {
    id.strip_prefix("CORE_").unwrap_or(id)
}
fn parse_decks(data: &[u8], fmt: &str, hero: &str) -> Option<Vec<Deck>> {
    let feed: Overview = serde_json::from_slice(data).ok()?;
    if feed.format != fmt
        || feed.rank_bracket != "legend-diamond"
        || feed.time_period != "last-patch"
        || !(-900..72 * 3600).contains(&(Utc::now() - feed.last_updated).num_seconds())
    {
        return None;
    }
    let decks: Vec<_> = feed
        .deck_stats
        .into_iter()
        .filter(|d| d.total_games > 0 && d.player_class.eq_ignore_ascii_case(hero))
        .filter_map(|d| {
            let mut cards = d.archetype_core_cards.unwrap_or_default();
            if let Some(v) = d.card_variations {
                cards.extend(v.added);
                for id in v.removed {
                    let i = cards.iter().position(|c| *c == id)?;
                    cards.swap_remove(i);
                }
            }
            if !matches!(cards.len(), 30 | 40) || cards.iter().any(String::is_empty) {
                return None;
            }
            Some(Deck {
                cards,
                games: d.total_games,
                name: d.archetype_name.unwrap_or_default(),
            })
        })
        .collect();
    (!decks.is_empty()).then_some(decks)
}

fn load_decks(root: &Path, fmt: &str, hero: &str) -> Option<Vec<Deck>> {
    let path = root.join(format!("meta-{fmt}.json"));
    let cache = || {
        fs::read(&path)
            .ok()
            .and_then(|data| parse_decks(&data, fmt, hero))
    };
    if path
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d.as_secs() < 6 * 3600)
    {
        if let Some(decks) = cache() {
            return Some(decks);
        }
    }
    (||{
        let url=format!("https://static.zerotoheroes.com/api/constructed/stats/decks/{fmt}/legend-diamond/last-patch/overview-from-hourly.gz.json");
        let mut data=vec![];
        ureq::get(&url).timeout(Duration::from_secs(25)).call().ok()?.into_reader().take(32*1024*1024).read_to_end(&mut data).ok()?;
        let decks=parse_decks(&data,fmt,hero)?;
        let tmp=path.with_extension("json.tmp");
        if fs::create_dir_all(root).and_then(|_|fs::write(&tmp,data)).is_ok(){let _=fs::rename(tmp,&path);}
        Some(decks)
    })().or_else(cache)
}

impl Model {
    pub fn predict(&self, originals: &[String], db: &CardDb) -> Prediction {
        let mut used = HashMap::new();
        for id in originals {
            *used.entry(base(id)).or_insert(0usize) += 1;
        }
        match self {
            Self::Arena { hot, teams } => {
                let mut rows = vec![];
                let mut names = HashSet::new();
                for team in teams {
                    if !used.contains_key(base(&team[0].id)) {
                        continue;
                    }
                    for c in team.iter().skip(1) {
                        if !used.contains_key(base(&c.id)) && names.insert(c.name.clone()) {
                            let mut r = row(c.clone(), 1, false);
                            r.name = format!("组 · {}", r.name);
                            rows.push(r);
                        }
                    }
                }
                let matched = !rows.is_empty();
                for (c, rate) in hot {
                    if rows.len() >= 8 {
                        break;
                    }
                    if *rate < 1. {
                        continue;
                    }
                    if used.contains_key(base(&c.id)) || !names.insert(c.name.clone()) {
                        continue;
                    }
                    let mut r = row(c.clone(), 1, false);
                    r.draw_prob_pct = *rate;
                    rows.push(r);
                }
                Prediction {
                    title: "可能携带".into(),
                    detail: if matched {
                        "组 · 传说团队关联牌   % · 职业选取率"
                    } else if hot.is_empty() {
                        "暂无职业样本"
                    } else {
                        "本职业选取率 · 非持有概率"
                    }
                    .into(),
                    rows,
                }
            }
            Self::Ladder(decks) => {
                let empty = |msg: &str| Prediction {
                    title: "套牌推测".into(),
                    detail: msg.into(),
                    rows: vec![],
                };
                if decks.is_empty() {
                    return empty("暂无新鲜样本");
                }
                if used.len() < 2 {
                    return empty("需见两种原始牌");
                }
                let mut weights: HashMap<&str, (&str, u64)> = HashMap::new();
                let mut names = HashMap::new();
                let mut total = 0u64;
                for deck in decks {
                    if !used
                        .iter()
                        .all(|(id, n)| deck.cards.iter().filter(|c| base(c) == *id).count() >= *n)
                    {
                        continue;
                    }
                    let weight = deck.games as u64;
                    total += weight;
                    *names.entry(&deck.name).or_insert(0u64) += weight;
                    let mut count = HashMap::new();
                    for id in &deck.cards {
                        let k = base(id);
                        let n = count.entry(k).or_insert(0usize);
                        *n += 1;
                        if *n == used.get(k).copied().unwrap_or_default() + 1 {
                            weights.entry(k).or_insert((id, 0)).1 += weight;
                        }
                    }
                }
                if total == 0 {
                    return empty("无吻合套牌");
                }
                let mut list: Vec<_> = weights.into_values().collect();
                list.sort_by_key(|&(id, n)| (std::cmp::Reverse(n), id));
                let rows = list
                    .into_iter()
                    .filter_map(|(id, n)| {
                        let mut r = row(db.get_by_id(id).or_else(|| db.get_by_id(base(id)))?, 1, false);
                        r.draw_prob_pct = 100. * n as f32 / total as f32;
                        Some(r)
                    })
                    .collect();
                let name = names
                    .into_iter()
                    .max_by_key(|&(k, v)| (v, k))
                    .map(|(k, _)| k.as_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or("匹配套牌");
                Prediction {
                    title: "套牌推测".into(),
                    detail: format!("剩余卡占比 · {name} · {total} 局"),
                    rows,
                }
            }
        }
    }
}

// 仅保存经套牌列校对的开局四张。点击过的其余传说不能作为证据。
#[derive(Serialize, Deserialize)]
struct Bundle {
    class: String,
    actual: Vec<String>,
}
pub fn remember(root: &Path, hero: &str, actual: &[Card]) {
    if actual.len() != 4 || actual.iter().filter(|c| c.rarity == "LEGENDARY").count() != 1 {
        return;
    }
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    let file = root.join("arena-teams-37.json");
    let mut teams: Vec<Bundle> = fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut ids: Vec<_> = actual.iter().map(|c| c.id.clone()).collect();
    ids.sort();
    if teams.iter().any(|t| t.class == hero && t.actual == ids) {
        return;
    }
    teams.push(Bundle {
        class: hero.to_string(),
        actual: ids,
    });
    if let Ok(b) = serde_json::to_vec(&teams) {
        let tmp = file.with_extension("json.tmp");
        if fs::write(&tmp, b).is_ok() {
            let _ = fs::rename(tmp, file);
        }
    }
}
fn read_teams(root: &Path, hero: &str, db: &CardDb) -> Vec<Vec<Card>> {
    let mut teams: Vec<Bundle> = fs::read(root.join("arena-teams-37.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let Some(saved) = fs::read(root.join("arena-verified.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
    {
        teams.push(saved);
    }
    teams
        .into_iter()
        .filter(|t| t.class == hero && t.actual.len() == 4)
        .filter_map(|t| {
            let mut cards = t
                .actual
                .iter()
                .map(|id| db.get_by_id(id))
                .collect::<Option<Vec<_>>>()?;
            cards.sort_by_key(|c| c.rarity != "LEGENDARY");
            (cards[0].rarity == "LEGENDARY" && cards[1].rarity != "LEGENDARY").then_some(cards)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights_subtract_played_copies_and_ignore_conflicts() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let make = |games, ids: Vec<&str>| Deck {
            games,
            name: "test".into(),
            cards: ids.into_iter().map(String::from).collect(),
        };
        let model = Model::Ladder(vec![
            make(3, vec!["CORE_CS2_029", "CS2_029", "CS2_024"]),
            make(1, vec!["CS2_029", "CS2_024", "CS2_033"]),
            make(100, vec!["CS2_029", "CS2_033"]),
        ]);
        assert!(model.predict(&["CS2_029".into()], &db).rows.is_empty());
        let p = model.predict(&["CS2_029".into(), "CS2_024".into()], &db);
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].draw_prob_pct, 75.);
        assert_eq!(p.rows[1].draw_prob_pct, 25.);
        assert_eq!(p.rows[0].card_id, "CS2_029");
        assert!(model
            .predict(&["CS2_029".into(), "CS2_024".into(), "CS2_029".into()], &db)
            .rows
            .is_empty());
    }
    #[test]
    fn arena_team_and_hot_cards_are_separate_and_deduplicated() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let c = |id| db.get_by_id(id).unwrap();
        let model = Model::Arena {
            hot: vec![(c("CS2_029"), 80.), (c("CS2_024"), 65.)],
            teams: vec![vec![c("CS2_033"), c("CS2_029")]],
        };
        let p = model.predict(&["CS2_033".into()], &db);
        assert_eq!(p.rows.len(), 2);
        assert!(p.rows[0].name.starts_with("组"));
        assert_eq!(p.rows[1].draw_prob_pct, 65.);
    }
    #[test]
    #[ignore = "联网核对标准、狂野与竞技场样本"]
    fn live_forecast() {
        let db = CardDb::new(Path::new("target/release/data"));
        for pool in [
            Pool::Ladder("standard", "MAGE".into()),
            Pool::Ladder("wild", "MAGE".into()),
            Pool::Arena(false, "WARRIOR".into()),
        ] {
            let model = pool.load(Path::new("target/test-prediction"), &db);
            let ids = match &model {
                Model::Ladder(decks) => {
                    assert!(!decks.is_empty(), "{pool:?}");
                    let mut cards = decks[0].cards.clone();
                    cards.sort();
                    cards.dedup();
                    cards.truncate(3);
                    cards
                }
                _ => vec![],
            };
            let p = model.predict(&ids, &db);
            eprintln!("{pool:?} {} {}", p.detail, p.rows.len());
            assert!(p.rows.len() >= 4);
        }
    }
}
