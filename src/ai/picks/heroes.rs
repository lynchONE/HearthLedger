//! 职业汇总只有对局数。选取倾向从各职业的选牌样本量估算，不以对局数代替开局次数。
use super::{cached_feed, load, Counts};
use crate::carddb::class_cn;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CLASSES: [&str; 11] = [
    "WARRIOR",
    "SHAMAN",
    "ROGUE",
    "PALADIN",
    "HUNTER",
    "DRUID",
    "WARLOCK",
    "MAGE",
    "PRIEST",
    "DEMONHUNTER",
    "DEATHKNIGHT",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    last_updated: DateTime<Utc>,
    time_period: String,
    stats: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    player_class: String,
    total_games: u32,
    totals_wins: u32,
}

#[derive(Debug, Default, Clone, Copy)]
struct Games {
    wins: u64,
    games: u64,
}

fn recent(time: DateTime<Utc>) -> bool {
    (-900..48 * 3600).contains(&(Utc::now() - time).num_seconds())
}

fn overview(bytes: &[u8]) -> Result<(DateTime<Utc>, [Games; 11]), String> {
    let data: Overview = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if data.time_period != "last-patch" || !recent(data.last_updated) {
        return Err("职业统计已过期".into());
    }
    let mut result = [Games::default(); 11];
    for r in data.stats {
        if r.total_games == 0 || r.totals_wins > r.total_games {
            continue;
        }
        if let Some(i) = CLASSES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&r.player_class))
        {
            result[i].games += u64::from(r.total_games);
            result[i].wins += u64::from(r.totals_wins);
        }
    }
    if result.iter().all(|g| g.games == 0) {
        return Err("缺少职业对局样本".into());
    }
    Ok((data.last_updated, result))
}

#[derive(Default)]
pub struct HeroStats {
    underground: bool,
    games: Option<(DateTime<Utc>, [Games; 11])>,
    drafts: Option<(DateTime<Utc>, [u64; 11])>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HeroRow {
    pub class: &'static str,
    pub name: &'static str,
    pub slot: Option<usize>,
    pub estimated_pick: Option<f64>,
    pub win_rate: Option<f64>,
    pub games: u64,
    pub personal: Option<Counts>,
    pub recommended: bool,
}

// 只累计完整识别且由同一套牌的游戏日志确认的选择。不保存截图或套牌 ID。
#[derive(Default, Serialize, Deserialize)]
pub struct Personal(std::collections::HashMap<String, Counts>);

impl Personal {
    pub fn read(root: &Path) -> Self {
        std::fs::read(root.join("arena-hero-picks.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn key(underground: bool, class: &str) -> String {
        format!("{}-{class}", if underground { "underground" } else { "arena" })
    }

    pub fn apply(&self, underground: bool, rows: &mut [HeroRow]) {
        for row in rows {
            row.personal = self
                .0
                .get(&Self::key(underground, row.class))
                .filter(|n| n.offered > 0 && n.picked <= n.offered)
                .copied();
        }
    }

    pub fn record(&mut self, underground: bool, options: &[String; 3], chosen: &str) -> bool {
        if !options.iter().any(|c| c == chosen)
            || options
                .iter()
                .enumerate()
                .any(|(i, c)| !CLASSES.contains(&c.as_str()) || options[..i].contains(c))
        {
            return false;
        }
        for class in options {
            let n = self.0.entry(Self::key(underground, class)).or_default();
            n.offered = n.offered.saturating_add(1);
            n.picked = n.picked.saturating_add(u32::from(class == chosen));
        }
        true
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let tmp = root.join("arena-hero-picks.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(tmp, root.join("arena-hero-picks.json"))
    }
}

impl HeroRow {
    pub fn rate(value: Option<f64>) -> String {
        value.map(|n| format!("{n:.1}%")).unwrap_or_else(|| "—".into())
    }
}

impl HeroStats {
    pub fn fetch(root: &Path, underground: bool, force: bool) -> Self {
        let mode = if underground { "arena-underground" } else { "arena" };
        let dir = root.join("arena-stats");
        let path = dir.join(format!("{mode}-classes.json"));
        let url = format!(
            "https://static.zerotoheroes.com/api/arena/stats/classes/{mode}/last-patch/overview.gz.json"
        );
        let games = cached_feed(&path, &url, force, |b| {
            let result = overview(b)?;
            Ok((result.0, result))
        })
        .ok()
        .map(|v| v.0);

        // 限制并发，复用单卡缓存。只用 0 胜以上分组，每次单选对应一次 picked。
        let mut samples = [None; 11];
        for (names, output) in CLASSES.chunks(4).zip(samples.chunks_mut(4)) {
            std::thread::scope(|scope| {
                for (name, slot) in names.iter().zip(output) {
                    let path = &dir;
                    scope.spawn(move || {
                        if let Ok((feed, _)) = load(path, mode, &name.to_ascii_lowercase(), force) {
                            let n = feed.rows.values().map(|r| u64::from(r.picked)).sum::<u64>();
                            *slot = Some((feed.time, n));
                        }
                    });
                }
            });
        }
        Self {
            underground,
            games,
            drafts: Self::validate(samples),
        }
    }

    fn validate(samples: [Option<(DateTime<Utc>, u64)>; 11]) -> Option<(DateTime<Utc>, [u64; 11])> {
        let oldest = samples.iter().flatten().map(|s| s.0).min()?;
        let mut counts = [0; 11];
        for (i, sample) in samples.into_iter().enumerate() {
            let (time, n) = sample?;
            if n == 0 || time - oldest > chrono::Duration::hours(6) {
                return None;
            }
            counts[i] = n;
        }
        let sum: u64 = counts.iter().sum();
        // 假设 11 职业等概率出现，每轮提供三个不同职业。超出概率范围则不展示。
        if counts.iter().any(|&n| n * 11 > sum * 3) {
            return None;
        }
        Some((oldest, counts))
    }

    pub fn rows(&self, underground: bool, options: &[String; 3]) -> Vec<HeroRow> {
        let valid = |t| self.underground == underground && recent(t);
        let games = self.games.filter(|s| valid(s.0)).map(|s| s.1).unwrap_or_default();
        let counts = self.drafts.filter(|s| valid(s.0)).map(|s| s.1);
        let mut rows: Vec<_> = CLASSES
            .iter()
            .enumerate()
            .map(|(i, &class)| {
                let g = games[i];
                HeroRow {
                    class,
                    name: class_cn(class),
                    slot: options.iter().position(|c| c == class),
                    estimated_pick: counts
                        .as_ref()
                        .map(|ns| 100. * ns[i] as f64 * 11. / (3. * ns.iter().sum::<u64>() as f64)),
                    win_rate: (g.games > 0).then(|| 100. * g.wins as f64 / g.games as f64),
                    games: g.games,
                    personal: None,
                    recommended: false,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.estimated_pick.partial_cmp(&a.estimated_pick).unwrap());
        let mut options = rows.iter_mut().filter(|r| r.slot.is_some());
        if let (Some(first), Some(second), Some(_)) = (options.next(), options.next(), options.next()) {
            first.recommended = first.estimated_pick > second.estimated_pick;
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_counts_need_a_confirmed_offer_and_stay_per_mode() {
        let mut p = Personal::default();
        let options = ["HUNTER", "MAGE", "SHAMAN"].map(String::from);
        assert!(!p.record(false, &options, "WARRIOR"));
        assert!(!p.record(false, &["HUNTER", "", "MAGE"].map(String::from), "MAGE"));
        assert!(!p.record(false, &["HUNTER", "MAGE", "MAGE"].map(String::from), "MAGE"));
        assert!(p.record(false, &options, "MAGE"));
        assert!(p.record(false, &options, "HUNTER"));
        let mut rows = HeroStats::default().rows(false, &options);
        p.apply(false, &mut rows);
        let n = rows.iter().find(|r| r.class == "MAGE").unwrap().personal.unwrap();
        assert_eq!((n.picked, n.offered), (1, 2));
        p.apply(true, &mut rows);
        assert!(rows.iter().all(|r| r.personal.is_none()));
    }

    #[test]
    fn estimate_requires_complete_contemporaneous_plausible_samples() {
        let now = Utc::now();
        let mut samples = [Some((now, 100)); 11];
        assert!(HeroStats::validate(samples).is_some());
        samples[5] = None;
        assert!(HeroStats::validate(samples).is_none());
        samples[5] = Some((now - chrono::Duration::hours(7), 100));
        assert!(HeroStats::validate(samples).is_none());
        samples[5] = Some((now, 500));
        assert!(HeroStats::validate(samples).is_none());
    }

    #[test]
    fn only_unique_leader_among_three_known_options_gets_star() {
        let mut ns = [100; 11];
        ns[0] = 200;
        ns[9] = 240;
        let stats = HeroStats {
            drafts: Some((Utc::now(), ns)),
            ..Default::default()
        };
        for (classes, best) in [
            (["SHAMAN", "WARRIOR", "ROGUE"], Some(1)),
            (["MAGE", "HUNTER", "ROGUE"], None),
            (["", "WARRIOR", "ROGUE"], None),
            (["WARRIOR", "WARRIOR", "MAGE"], None),
        ] {
            let rows = stats.rows(false, &classes.map(String::from));
            assert_eq!(rows.iter().find(|r| r.recommended).and_then(|r| r.slot), best);
            assert_eq!(HeroRow::rate(rows[0].estimated_pick), "65.7%");
        }
        let options = ["MAGE", "WARRIOR", "ROGUE"].map(String::from);
        assert!(stats
            .rows(true, &options)
            .iter()
            .all(|r| r.estimated_pick.is_none() && !r.recommended));
        let old = HeroStats {
            drafts: Some((Utc::now() - chrono::Duration::days(3), ns)),
            ..Default::default()
        };
        assert!(old
            .rows(false, &options)
            .iter()
            .all(|r| r.estimated_pick.is_none() && !r.recommended));
    }

    #[test]
    fn wins_group_by_class_and_do_not_substitute_for_picks() {
        let data = serde_json::json!({"lastUpdated":Utc::now(),"timePeriod":"last-patch","stats":[
            {"playerClass":"mage","totalGames":98,"totalsWins":50},
            {"playerClass":"mage","totalGames":2,"totalsWins":1},
            {"playerClass":"mage","totalGames":2,"totalsWins":3}
        ]});
        let stats = HeroStats {
            games: Some(overview(data.to_string().as_bytes()).unwrap()),
            ..Default::default()
        };
        let rows = stats.rows(false, &Default::default());
        let mage = rows.iter().find(|r| r.class == "MAGE").unwrap();
        assert_eq!(mage.win_rate, Some(51.));
        assert!(mage.estimated_pick.is_none());
        assert_eq!(mage.games, 100);
    }

    #[test]
    #[ignore = "联网验证普通与地下竞技场职业汇总和选牌样本"]
    fn live_heroes() {
        for mode in [false, true] {
            let stats = HeroStats::fetch(Path::new("target/test-heroes"), mode, true);
            let rows = stats.rows(mode, &["MAGE", "DRUID", "HUNTER"].map(String::from));
            for r in &rows {
                eprintln!(
                    "{} {} {} {} {}",
                    mode,
                    r.class,
                    r.games,
                    HeroRow::rate(r.estimated_pick),
                    HeroRow::rate(r.win_rate)
                );
                assert!(r.estimated_pick.is_some() && r.win_rate.is_some());
            }
            assert_eq!(rows.iter().filter(|r| r.recommended).count(), 1);
        }
    }
}
