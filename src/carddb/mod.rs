pub mod builtin;
mod client;
pub mod impact;
pub mod official;
pub mod preview;
pub mod tiles;

use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
/// 单张炉石传说中文卡牌元数据
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Card {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "dbfId", default)]
    pub dbf_id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub text: String,
    #[serde(rename = "cardClass", default)]
    pub card_class: String,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub cost: i32,
    /// 鲜血、冰霜、邪恶的最低需求。
    #[serde(default)]
    pub rune_cost: [u8;3],
    #[serde(default)]
    pub attack: i32,
    #[serde(default)]
    pub health: i32,
    #[serde(default)]
    pub durability: i32,
    #[serde(default)]
    pub armor: i32,
    #[serde(rename = "type", default)]
    pub card_type: String,
    #[serde(default)]
    pub rarity: String,
    #[serde(default)]
    pub set: String,
    #[serde(default)]
    pub race: String,
    #[serde(default)]
    pub races: Vec<String>,
    #[serde(default)]
    pub mechanics: Vec<String>,
    #[serde(rename = "spellSchool", default)]
    pub spell_school: String,
    #[serde(default)]
    pub collectible: bool,
    #[serde(rename = "techLevel", default)]
    pub tech_level: i32,
}

impl Card {
    /// 返回清洗 HTML 标签与控制符号后的中文卡牌文本
    pub fn clean_text(&self) -> String {
        static HTML_RE: OnceLock<Regex> = OnceLock::new();
        static SPACE_RE: OnceLock<Regex> = OnceLock::new();
        let html_re = HTML_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
        let space_re = SPACE_RE.get_or_init(|| Regex::new(r"\s+").unwrap());

        let s = html_re.replace_all(&self.text, "");
        let s = s
            .replace("[x]", "")
            .replace('\n', " ")
            .replace('$', "")
            .replace('#', "");
        space_re.replace_all(s.trim(), " ").to_string()
    }

    pub fn has_mechanic(&self, mech: &str) -> bool {
        self.mechanics.iter().any(|m| m.eq_ignore_ascii_case(mech))
    }

    pub fn primary_race(&self) -> &str {
        if !self.race.is_empty() {
            &self.race
        } else if let Some(first) = self.races.first() {
            first
        } else {
            ""
        }
    }

    pub fn matches_class(&self, class_filter: &str) -> bool {
        if class_filter.is_empty() || class_filter.eq_ignore_ascii_case("ALL") {
            return true;
        }
        if self.card_class.eq_ignore_ascii_case(class_filter)
            || self.card_class.eq_ignore_ascii_case("NEUTRAL")
        {
            return true;
        }
        self.classes.iter().any(|c| c.eq_ignore_ascii_case(class_filter))
    }
}

/// 职业英文标识转中文名称
pub fn class_cn(class_id: &str) -> &'static str {
    match class_id.to_uppercase().as_str() {
        "MAGE" => "法师",
        "WARRIOR" => "战士",
        "HUNTER" => "猎人",
        "PALADIN" => "圣骑士",
        "PRIEST" => "牧师",
        "ROGUE" => "潜行者",
        "SHAMAN" => "萨满祭司",
        "WARLOCK" => "术士",
        "DRUID" => "德鲁伊",
        "DEMONHUNTER" => "恶魔猎手",
        "DEATHKNIGHT" => "死亡骑士",
        "NEUTRAL" => "中立",
        _ => "未知职业",
    }
}

/// 种族英文标识转中文名称
pub fn race_cn(race: &str) -> &'static str {
    match race.to_uppercase().as_str() {
        "BEAST" => "野兽",
        "DEMON" => "恶魔",
        "DRAGON" => "龙",
        "ELEMENTAL" => "元素",
        "MECHANICAL" => "机械",
        "MURLOC" => "鱼人",
        "PIRATE" => "海盗",
        "TOTEM" => "图腾",
        "QUILBOAR" => "野猪人",
        "NAGA" => "纳迦",
        "UNDEAD" => "亡灵",
        "DRAENEI" => "德莱尼",
        "ALL" => "融合全种族",
        _ => "",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CardDbStatus {
    pub total_cards: usize,
    pub collectible_cards: usize,
    pub source: String,
    pub updated_at: String,
    pub cache_path: String,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub card: Card,
    pub score: f64,
}

struct InnerDb {
    by_id: HashMap<String, Card>,
    by_id_upper: HashMap<String, Card>,
    by_dbf: HashMap<u32, Card>,
    collectible: Vec<Card>,
    all: Vec<Card>,
    source: String,
    updated_at: String,
}

/// 线程安全中文卡牌数据库（支持本地缓存与在线一键同步）
pub struct CardDb {
    cache_path: PathBuf,
    inner: RwLock<InnerDb>,
    pub images: official::Images,
    sync_lock: std::sync::Mutex<()>,
}

impl CardDb {
    pub fn new(data_dir: &Path) -> Self {
        let cache_path = data_dir.join("official/catalog.json");
        let db = Self {
            cache_path,
            images: Default::default(),
            sync_lock: Default::default(),
            inner: RwLock::new(InnerDb {
                by_id: HashMap::new(),
                by_id_upper: HashMap::new(),
                by_dbf: HashMap::new(),
                collectible: Vec::new(),
                all: Vec::new(),
                source: String::new(),
                updated_at: String::new(),
            }),
        };

        if db.load_cache().is_err() {
            db.replace_cards(
                builtin::builtin_cards(),
                "内置离线中文核心卡库（建议在面板点击同步最新全量库）",
            );
        }
        db
    }

    fn replace_cards(&self, cards: Vec<Card>, source: &str) {
        let mut by_id = HashMap::with_capacity(cards.len());
        let mut by_id_upper = HashMap::with_capacity(cards.len());
        let mut by_dbf = HashMap::with_capacity(cards.len());
        let mut collectible = Vec::with_capacity(cards.len() / 3);

        let official_sets = cards.iter().any(|c| c.set == "1637");
        for c in &cards {
            if c.id.is_empty() {
                continue;
            }
            by_id.insert(c.id.clone(), c.clone());
            by_id_upper.insert(c.id.to_uppercase(), c.clone());
            if c.dbf_id > 0 {
                by_dbf.insert(c.dbf_id, c.clone());
            }
            if c.collectible
                && (!official_sets || !c.set.is_empty())
                && matches!(
                    c.card_type.as_str(),
                    "MINION" | "SPELL" | "WEAPON" | "HERO" | "LOCATION"
                )
            {
                collectible.push(c.clone());
            }
        }

        let mut guard = self.inner.write().unwrap();
        guard.by_id = by_id;
        guard.by_id_upper = by_id_upper;
        guard.by_dbf = by_dbf;
        guard.collectible = collectible;
        guard.all = cards;
        guard.source = source.to_string();
        guard.updated_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    }

    pub fn status(&self) -> CardDbStatus {
        let guard = self.inner.read().unwrap();
        CardDbStatus {
            total_cards: guard.by_id.len(),
            collectible_cards: guard.collectible.len(),
            source: guard.source.clone(),
            updated_at: guard.updated_at.clone(),
            cache_path: self.cache_path.to_string_lossy().to_string(),
        }
    }

    pub fn rune_cost(&self, id: &str) -> [u8;3] {
        let db = self.inner.read().unwrap();
        db.by_id.get(id).or_else(||id.strip_prefix("CORE_").and_then(|base|db.by_id.get(base)))
            .map_or([0;3], |c|c.rune_cost)
    }

    pub fn get_by_id(&self, id: &str) -> Option<Card> {
        let guard = self.inner.read().unwrap();
        guard
            .by_id
            .get(id)
            .or_else(|| guard.by_id_upper.get(&id.to_uppercase()))
            .cloned()
    }

    pub fn get_by_dbf_id(&self, dbf_id: u32) -> Option<Card> {
        let guard = self.inner.read().unwrap();
        guard.by_dbf.get(&dbf_id).cloned()
    }

    /// 模糊搜索可收集中文卡牌（支持前缀、包含与 OCR 错别字容错匹配）
    pub fn search(&self, query: &str, class_filter: &str, limit: usize) -> Vec<SearchHit> {
        let q = normalize_text(query);
        if q.is_empty() {
            return Vec::new();
        }
        let limit = limit.max(1);
        let guard = self.inner.read().unwrap();
        let pool = if guard.collectible.is_empty() {
            &guard.all
        } else {
            &guard.collectible
        };

        let mut best_by_name: HashMap<String, SearchHit> = HashMap::new();
        for c in pool {
            if c.card_type == "HERO" || c.card_type == "HERO_POWER" {
                continue;
            }
            if !c.matches_class(class_filter) {
                continue;
            }
            let score = compute_match_score(&q, c);
            if score < 0.28 {
                continue;
            }
            match best_by_name.get(&c.name) {
                Some(prev)
                    if prev.score > score + 0.001
                        || ((prev.score - score).abs() <= 0.001 && !c.id.starts_with("CORE_")) => {}
                _ => {
                    best_by_name.insert(
                        c.name.clone(),
                        SearchHit {
                            card: c.clone(),
                            score,
                        },
                    );
                }
            }
        }

        let mut out: Vec<SearchHit> = best_by_name.into_values().collect();
        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.card.cost.cmp(&b.card.cost))
                .then_with(|| a.card.name.cmp(&b.card.name))
        });
        out.truncate(limit);
        out
    }

    /// 独立核对弧形卡名和说明。短的公共关键词（如“嘲讽”）不能单独确定卡牌。
    pub fn match_draft(&self, titles: &[String], rules: &str, class: &str) -> Option<Card> {
        let titles: Vec<_> = titles
            .iter()
            .map(|s| normalize_text(s))
            .filter(|s| s.chars().count() >= 2)
            .collect();
        let rules = normalize_text(rules);
        let n = rules.chars().count();
        let guard = self.inner.read().unwrap();
        let mut best: Option<&Card> = None;
        let (mut first, mut second) = (0., 0.);
        for c in guard.collectible.iter().filter(|c| c.matches_class(class)) {
            let name = normalize_text(&c.name);
            let title = titles
                .iter()
                .map(|s| similarity(s, &name))
                .fold(0.0_f64, f64::max);
            let printed = normalize_text(&c.clean_text());
            let text = if n >= 8 { similarity(&rules, &printed) } else { 0. };
            let mut score = (title + 0.23 * text).max(text + 0.23 * title);
            // 残缺说明和弧形卡名独立互证。只认包含连续原文的片段，不能只凭通用关键词。
            // 短效果不能独立定牌。卡名大致吻合时，允许说明漏掉一个字或一行关键词。
            if (5..8).contains(&n) && title >= 0.65 && printed.chars().count() <= n + 3 {
                let (matched, run) = aligned_rules(&rules, &printed);
                if matched >= 5 && matched + 1 >= n && run >= 4 {
                    score = score.max(title + 0.18 * matched as f64 / n as f64);
                }
            }
            if ((title >= 0.48 && n >= 7) || (n >= 14 && text >= 0.48)) && printed.chars().count() >= 8 {
                let (matched, run) = aligned_rules(&rules, &printed);
                if run >= 4 && matched >= 6 {
                    let coverage = matched as f64 / rules.chars().count() as f64;
                    // 多行说明的最后一行有时位于卡框边缘。长片段中要求严格的顺序与连续匹配。
                    if n >= 14 && run >= 7 && coverage >= 0.88 && matched * 2 >= printed.chars().count() {
                        score = score.max(0.58 * coverage + 0.42 * text);
                    }
                    if title >= 0.48 && coverage >= 0.68 {
                        score = score.max(0.52 * title + 0.55 * coverage + 0.10 * text);
                    }
                }
            }
            if best.is_some_and(|b| b.name == c.name) {
                if score > first {
                    first = score;
                    best = Some(c);
                }
            } else if score > first {
                second = first;
                first = score;
                best = Some(c);
            } else if score > second {
                second = score;
            }
        }
        if first >= 0.79 && first - second > 0.055 {
            best.cloned()
        } else {
            None
        }
    }

    /// 仅在纯文字未确认时使用。要求至少两项数字一致，并有可区分的卡名或正文。
    pub fn match_minion(
        &self,
        titles: &[String],
        rules: &str,
        class: &str,
        numbers: [Option<i32>; 3],
    ) -> Option<Card> {
        let count = numbers.iter().flatten().count();
        if count < 2 {
            return None;
        }
        let titles: Vec<_> = titles
            .iter()
            .map(|t| normalize_text(t))
            .filter(|s| s.chars().count() >= 3)
            .collect();
        let rules = normalize_text(rules);
        let n = rules.chars().count();
        let db = self.inner.read().unwrap();
        let mut hits = Vec::new();
        for card in &db.collectible {
            if card.card_type != "MINION"
                || !card.matches_class(class)
                || numbers
                    .into_iter()
                    .zip([card.cost, card.attack, card.health])
                    .any(|(read, value)| read.is_some_and(|d| d != value))
            {
                continue;
            }
            let name = normalize_text(&card.name);
            let title = titles
                .iter()
                .map(|s| similarity(s, &name))
                .fold(0.0_f64, f64::max);
            let printed = normalize_text(&card.clean_text());
            let (matched, run) = aligned_rules(&rules, &printed);
            let text = if n >= 5 && run >= 4 && matched * 2 >= printed.chars().count() {
                matched as f64 / n as f64
            } else {
                0.
            };
            let score = title.max(text) + 0.35 * title.min(text);
            if title >= 0.45 || (n >= 8 && run >= 5) {
                hits.push((score, card));
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (top, best) = *hits.first()?;
        let runner = hits.iter().find(|(_, c)| c.name != best.name).map_or(0., |p| p.0);
        let threshold = if count == 3 { 0.72 } else { 0.86 };
        (top >= threshold && top - runner >= 0.12).then(|| best.clone())
    }

    /// 为 Windows 原生 OCR 文本匹配最佳候选卡牌
    pub fn match_best_ocr(&self, ocr_text: &str, class_filter: &str) -> Option<(Card, f64)> {
        let mut hits = self.search(ocr_text, class_filter, 1);
        if hits.is_empty() || hits[0].score < 0.42 {
            if !class_filter.is_empty() {
                hits = self.search(ocr_text, "", 1);
            }
        }
        hits.into_iter()
            .next()
            .filter(|h| h.score >= 0.42)
            .map(|h| (h.card, h.score))
    }

    /// 查询某职业所有常见奥秘牌
    pub fn secrets_for_class(&self, class_id: &str) -> Vec<Card> {
        let guard = self.inner.read().unwrap();
        let mut by_name: HashMap<String, Card> = HashMap::new();
        for c in &guard.collectible {
            if c.card_class.eq_ignore_ascii_case(class_id) && c.has_mechanic("SECRET") {
                by_name.insert(c.name.clone(), c.clone());
            }
        }
        let mut list: Vec<Card> = by_name.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }
}

fn normalize_text(input: &str) -> String {
    input
        .trim()
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric() || is_cjk(*ch))
        .collect()
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

fn compute_match_score(q: &str, c: &Card) -> f64 {
    if q.eq_ignore_ascii_case(&normalize_text(&c.id)) {
        return 1.0;
    }
    let name = normalize_text(&c.name);
    if name.is_empty() {
        return 0.0;
    }
    if q == name {
        return 1.0;
    }
    let q_chars: Vec<char> = q.chars().collect();
    let n_chars: Vec<char> = name.chars().collect();

    if name.starts_with(q) {
        return 0.92 + 0.06 * (q_chars.len() as f64 / n_chars.len() as f64);
    }
    if name.contains(q) {
        return 0.80 + 0.10 * (q_chars.len() as f64 / n_chars.len() as f64);
    }
    if q.contains(&name) && n_chars.len() >= 2 {
        return 0.85;
    }

    // 计算字符重合度与编辑距离（对 OCR 误识别 1~2 字有极佳鲁棒性）
    let mut used = vec![false; n_chars.len()];
    let mut common = 0usize;
    for &qc in &q_chars {
        for (idx, &nc) in n_chars.iter().enumerate() {
            if !used[idx] && qc == nc {
                used[idx] = true;
                common += 1;
                break;
            }
        }
    }
    if common == 0 {
        return 0.0;
    }
    let max_len = q_chars.len().max(n_chars.len()) as f64;
    let overlap = common as f64 / max_len;
    let dist = levenshtein(&q_chars, &n_chars) as f64;
    let sim = (1.0 - dist / max_len).max(0.0);
    0.55 * overlap + 0.45 * sim
}

// 统计顺序一致的字符和最长连续片段，允许一整行或斜体尾注未读到。
fn aligned_rules(read: &str, printed: &str) -> (usize, usize) {
    let b = printed.chars().collect::<Vec<_>>();
    let mut subseq = vec![0usize; b.len() + 1];
    let mut run = vec![0usize; b.len() + 1];
    let mut longest = 0;
    for a in read.chars() {
        let mut diag = 0;
        for (j, &c) in b.iter().enumerate() {
            let old = subseq[j + 1];
            subseq[j + 1] = if a == c { diag + 1 } else { subseq[j].max(old) };
            diag = old;
        }
        for j in (0..b.len()).rev() {
            run[j + 1] = if a == b[j] { run[j] + 1 } else { 0 };
            longest = longest.max(run[j + 1]);
        }
    }
    (subseq[b.len()], longest)
}

fn similarity(a: &str, b: &str) -> f64 {
    let (n, m) = (a.chars().count(), b.chars().count());
    if n.min(m) == 0 || n.min(m) * 2 < n.max(m) {
        return 0.;
    }
    let (a, b) = (a.chars().collect::<Vec<_>>(), b.chars().collect::<Vec<_>>());
    1. - levenshtein(&a, &b) as f64 / n.max(m) as f64
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let (la, lb) = (a.len(), b.len());
    if la == 0 {
        return lb;
    }
    if lb == 0 {
        return la;
    }
    let mut prev: Vec<usize> = (0..=lb).collect();
    let mut curr = vec![0usize; lb + 1];
    for i in 1..=la {
        curr[0] = i;
        for j in 1..=lb {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[lb]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_requires_distinctive_text_or_title() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        assert!(db.match_draft(&[], "嘲讽", "MAGE").is_none());
        assert!(db.match_draft(&["火球术".into()], "", "DRUID").is_none());
        assert_eq!(
            db.match_draft(&["火球术".into()], "", "MAGE").unwrap().name,
            "火球术"
        );
        let card = db.get_by_id("CS2_024").unwrap();
        assert_eq!(
            db.match_draft(&["寒冰前".into()], &card.clean_text(), "MAGE")
                .unwrap()
                .name,
            "寒冰箭"
        );
    }

    #[test]
    fn short_rules_corroborate_a_split_glyph_but_never_choose_alone() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        let card = |id: &str, name: &str, text: &str| Card {
            id: id.into(),
            name: name.into(),
            text: text.into(),
            collectible: true,
            card_type: "MINION".into(),
            card_class: "NEUTRAL".into(),
            ..Default::default()
        };
        let miner = card("WW_001", "狗头人矿工", "战吼：发掘一个宝藏。");
        let other = card("other", "狗头人地卜师", "法术伤害+1");
        db.replace_cards(vec![miner.clone(), other], "test");
        let broken = ["狗 头 人 石 广 工".to_string()];
        let partial = "发 掘 一 个 藏 。";
        assert!(db.match_draft(&[], partial, "HUNTER").is_none());
        assert!(db.match_draft(&broken, "战吼", "HUNTER").is_none());
        assert_eq!(db.match_draft(&broken, partial, "HUNTER").unwrap().id, "WW_001");
        let similar = card("similar", "狗头人石工", "战吼：发掘一个宝藏。");
        db.replace_cards(vec![miner, similar], "test");
        assert!(db
            .match_draft(&["狗头人木工".into()], partial, "HUNTER")
            .is_none());
    }

    #[test]
    fn test_fuzzy_and_ocr_card_search() {
        let tmp = std::env::temp_dir().join("hearthledger_carddb_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);

        let hits = db.search("火球", "MAGE", 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].card.name, "火球术");

        // 模拟 OCR 识别错一个字："火球木" -> 依然应精准匹配到 "火球术"
        let (matched, score) = db
            .match_best_ocr("火球木", "MAGE")
            .expect("OCR 容错应成功匹配火球术");
        assert_eq!(matched.name, "火球术");
        assert!(score > 0.55);

        let secrets = db.secrets_for_class("MAGE");
        assert!(secrets.iter().any(|c| c.name == "法术反制"));
    }
}
