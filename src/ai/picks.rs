//! 从公开的选牌汇总读取本补丁的全职业和职业样本。不上传截图、套牌、日志或账号。
use crate::carddb::{class_cn, Card};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Read, path::Path, time::Duration};
pub mod heroes;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Counts {
    pub offered: u32,
    pub picked: u32,
}
impl Counts {
    pub fn percent(self) -> f32 {
        100. * self.picked as f32 / self.offered as f32
    }
    // 直接比较分数，避免百分比取整把不同选取率误判成并列。
    pub fn compare_rate(self, other: Self) -> std::cmp::Ordering {
        (self.picked as u64 * other.offered as u64).cmp(&(other.picked as u64 * self.offered as u64))
    }
    pub fn detail(self) -> String {
        format!("{:.1}%（{}/{}）", self.percent(), self.picked, self.offered)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    last_update_date: DateTime<Utc>,
    context: String,
    stats: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    card_id: String,
    stats_by_wins: HashMap<String, Counts>,
}
#[derive(Debug)]
struct Feed {
    time: DateTime<Utc>,
    rows: HashMap<String, Counts>,
}
impl Feed {
    fn recent(&self) -> bool {
        (-900..48 * 3600).contains(&(Utc::now() - self.time).num_seconds())
    }
    fn parse(data: &[u8], context: &str) -> Result<Self, String> {
        let source: Source = serde_json::from_slice(data).map_err(|e| format!("统计格式变化 {e}"))?;
        if source.context.split('-').next() != Some(context) {
            return Err("统计职业不符".into());
        }
        let mut feed = Self {
            time: source.last_update_date,
            rows: HashMap::new(),
        };
        if !feed.recent() {
            return Err("统计数据已过期".into());
        }
        for entry in source.stats {
            // 4/6/8 胜分组是 0 胜以上的子集，不能累加。
            let Some(&n) = entry.stats_by_wins.get("0") else {
                continue;
            };
            if n.offered == 0 || n.picked > n.offered || entry.card_id.is_empty() {
                continue;
            }
            feed.rows.insert(entry.card_id, n);
        }
        if feed.rows.is_empty() {
            return Err("没有有效选取样本".into());
        }
        Ok(feed)
    }
    fn lookup(&self, id: &str) -> Option<Counts> {
        if !self.recent() {
            return None;
        }
        self.rows
            .get(id)
            .or_else(|| {
                if let Some(base) = id.strip_prefix("CORE_") {
                    self.rows.get(base)
                } else {
                    self.rows.get(&format!("CORE_{id}"))
                }
            })
            .copied()
    }
}
const URL: &str = "https://static.zerotoheroes.com/api/arena/stats/draft";
fn load(dir: &Path, mode: &str, context: &str, force: bool) -> Result<(Feed, bool), String> {
    let path = dir.join(format!("{mode}-{context}.json"));
    let url = format!("{URL}/{mode}/last-patch/{context}.gz.json");
    cached_feed(&path, &url, force, |bytes| {
        let feed = Feed::parse(bytes, context)?;
        if feed.rows.len() < 20 {
            return Err("统计不完整".into());
        }
        Ok((feed.time, feed))
    })
}

fn cached_feed<T>(
    path: &Path,
    url: &str,
    force: bool,
    parse: impl Fn(&[u8]) -> Result<(DateTime<Utc>, T), String>,
) -> Result<(T, bool), String> {
    let cached = std::fs::read(path).ok().and_then(|b| parse(&b).ok());
    if !force
        && path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() < 3 * 3600)
    {
        if let Some((_, f)) = cached {
            return Ok((f, false));
        }
    }
    let fresh = (|| -> Result<T, String> {
        let mut bytes = Vec::new();
        ureq::get(url)
            .timeout(Duration::from_secs(12))
            .call()
            .map_err(|e| e.to_string())?
            .into_reader()
            .take(4 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let (time, f) = parse(&bytes)?;
        if cached.as_ref().is_some_and(|c| c.0 > time) {
            return Err("服务返回旧统计".into());
        }
        let tmp = path.with_extension(format!("{:?}.tmp", std::thread::current().id()));
        if std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| std::fs::write(&tmp, &bytes))
            .is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
        Ok(f)
    })();
    match fresh {
        Ok(feed) => Ok((feed, false)),
        Err(e) => cached.map(|(_, f)| (f, true)).ok_or(e),
    }
}
#[derive(Default)]
pub struct PickStats {
    underground: bool,
    class: String,
    global: Option<Feed>,
    hero: Option<Feed>,
    cached: bool,
}
impl PickStats {
    pub fn fetch(dir: &str, underground: bool, class: &str, force: bool) -> Self {
        let mode = if underground { "arena-underground" } else { "arena" };
        let dir = Path::new(dir).join("arena-stats");
        let global = load(&dir, mode, "global", force).ok();
        let hero = if class_cn(class) != "未知职业" {
            load(&dir, mode, &class.to_ascii_lowercase(), force).ok()
        } else {
            None
        };
        let cached = global.as_ref().is_some_and(|p| p.1) || hero.as_ref().is_some_and(|p| p.1);
        Self {
            underground,
            class: class.into(),
            global: global.map(|p| p.0),
            hero: hero.map(|p| p.0),
            cached,
        }
    }
    pub fn popular(&self, db: &crate::carddb::CardDb) -> Vec<(Card, f32)> {
        let Some(feed) = self.hero.as_ref().filter(|f| f.recent()) else {
            return vec![];
        };
        let mut list: Vec<_> = feed
            .rows
            .iter()
            .filter(|(_, n)| n.offered >= 30 && n.picked > 0)
            .filter_map(|(id, n)| db.get_by_id(id).map(|c| (c, n.percent())))
            .collect();
        list.sort_by(|(a, x), (b, y)| y.total_cmp(x).then(a.id.cmp(&b.id)));
        list
    }
    pub fn summary(&self) -> String {
        let mode = if self.underground {
            "地下竞技场"
        } else {
            "普通竞技场"
        };
        let Some(g) = self.global.as_ref().filter(|f| f.recent()) else {
            return format!("{mode} · 暂无全职业样本，暂不推荐");
        };
        let local = if self.cached { " · 离线缓存" } else { "" };
        let hero = self
            .hero
            .as_ref()
            .filter(|f| f.recent())
            .map(|f| format!(" · {} {} 张", class_cn(&self.class), f.rows.len()))
            .unwrap_or_default();
        format!(
            "{mode} · 本补丁 · 全职业 {} 张{hero} · {} 更新{local}",
            g.rows.len(),
            g.time.with_timezone(&Local).format("%m-%d %H:%M")
        )
    }
    pub fn get(&self, class: &str, card: &Card) -> (Option<Counts>, Option<Counts>) {
        let all = self.global.as_ref().and_then(|f| f.lookup(&card.id));
        let hero = self
            .hero
            .as_ref()
            .filter(|_| self.class == class)
            .and_then(|f| f.lookup(&card.id));
        (all, hero)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_and_class_counts_never_add_overlapping_win_groups() {
        let make = |date: DateTime<Utc>| {
            serde_json::json!({"lastUpdateDate":date,"context":"hunter-hero_05bp","stats":[
        {"cardId":"A","statsByWins":{"0":{"offered":200,"picked":81},"4":{"offered":80,"picked":52}}},
        {"cardId":"B","statsByWins":{"0":{"offered":1,"picked":2}}},
        {"cardId":"C","statsByWins":{"4":{"offered":2,"picked":1}}}]})
            .to_string()
            .into_bytes()
        };
        let bytes = make(Utc::now());
        let f = Feed::parse(&bytes, "hunter").unwrap();
        assert_eq!(f.lookup("CORE_A").unwrap().picked, 81);
        assert_eq!(f.rows.len(), 1);
        assert!(Feed::parse(&bytes, "global").is_err());
        assert!(Feed::parse(&make(Utc::now() - chrono::Duration::days(3)), "hunter").is_err());
        assert_eq!(
            Counts {
                offered: 10,
                picked: 4
            }
            .compare_rate(Counts {
                offered: 5,
                picked: 2
            }),
            std::cmp::Ordering::Equal
        );
    }
    #[test]
    #[ignore = "需要联网核验公开选牌汇总"]
    fn live_feed() {
        let root = Path::new("target/release/data/arena-stats");
        for (mode, context) in [
            ("arena", "global"),
            ("arena", "hunter"),
            ("arena-underground", "global"),
        ] {
            let (f, stale) = load(root, mode, context, true).unwrap();
            assert!(!stale);
            eprintln!(
                "{mode} {context} {} {} {:?}",
                f.time,
                f.rows.len(),
                ["TTN_714", "WW_001", "CORE_AT_062"].map(|id| f.lookup(id))
            );
            assert!(f.rows.len() > 20);
        }
    }
}
