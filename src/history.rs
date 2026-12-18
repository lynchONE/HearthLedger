//! 本地对局战绩历史（持久化至 `data/matches.json`，零联网零内存读取）。
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_RECORDS: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRecord {
    pub timestamp: i64,
    pub mode: String,
    pub my_class: String,
    pub opp_class: String,
    pub deck_name: String,
    pub deck_code: String,
    pub won: bool,
    pub duration_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct MatchHistory {
    pub records: Vec<MatchRecord>,
}

impl MatchHistory {
    pub fn file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("matches.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        if data_dir.as_os_str().is_empty() {
            return Self::default();
        }
        let path = Self::file_path(data_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let records = serde_json::from_str::<Vec<MatchRecord>>(&raw).unwrap_or_default();
        Self { records }
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        if data_dir.as_os_str().is_empty() {
            return Ok(());
        }
        fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
        let json = serde_json::to_string(&self.records).map_err(|e| format!("序列化战绩历史失败: {e}"))?;
        fs::write(Self::file_path(data_dir), json).map_err(|e| format!("保存战绩历史失败: {e}"))
    }

    pub fn push(&mut self, rec: MatchRecord) {
        self.records.push(rec);
        if self.records.len() > MAX_RECORDS {
            let drain = self.records.len() - MAX_RECORDS;
            self.records.drain(0..drain);
        }
    }

    fn same_deck(r: &MatchRecord, deck_code: &str, deck_name: &str, my_class: &str) -> bool {
        if !deck_code.is_empty() && !r.deck_code.is_empty() {
            return r.deck_code == deck_code;
        }
        if !deck_name.is_empty() && !r.deck_name.is_empty() {
            return r.deck_name == deck_name && r.my_class.eq_ignore_ascii_case(my_class);
        }
        !my_class.is_empty() && r.my_class.eq_ignore_ascii_case(my_class)
    }

    /// 返回当前套牌总 `(胜, 负)`
    pub fn deck_stats(&self, deck_code: &str, deck_name: &str, my_class: &str) -> (u32, u32) {
        let mut w = 0u32;
        let mut l = 0u32;
        for r in &self.records {
            if Self::same_deck(r, deck_code, deck_name, my_class) {
                if r.won {
                    w += 1;
                } else {
                    l += 1;
                }
            }
        }
        (w, l)
    }

    /// 返回当前套牌对阵指定职业 `(胜, 负)`
    pub fn matchup_stats(
        &self,
        deck_code: &str,
        deck_name: &str,
        my_class: &str,
        opp_class: &str,
    ) -> (u32, u32) {
        if opp_class.is_empty() {
            return (0, 0);
        }
        let mut w = 0u32;
        let mut l = 0u32;
        for r in &self.records {
            if r.opp_class.eq_ignore_ascii_case(opp_class)
                && Self::same_deck(r, deck_code, deck_name, my_class)
            {
                if r.won {
                    w += 1;
                } else {
                    l += 1;
                }
            }
        }
        (w, l)
    }

    pub fn summary(&self) -> (usize, usize, usize) {
        let total = self.records.len();
        let wins = self.records.iter().filter(|r| r.won).count();
        (total, wins, total.saturating_sub(wins))
    }

    pub fn delete_by_timestamp(&mut self, ts: i64) -> bool {
        if let Some(pos) = self.records.iter().rposition(|r| r.timestamp == ts) {
            self.records.remove(pos);
            true
        } else {
            false
        }
    }

    /// 推算当前竞技场轮次胜负与最近对局（从最新记录逆序统计同职业竞技场，遇 3 负或 12 胜封顶停止）
    pub fn arena_session_summary(&self, my_class: &str, limit: usize) -> (u32, u32, Vec<(String, bool)>) {
        let mut wins = 0u32;
        let mut losses = 0u32;
        let mut recent: Vec<(String, bool)> = Vec::new();
        for r in self.records.iter().rev() {
            let is_arena = r.mode.contains("ARENA") || r.mode == "ArenaMatch";
            if !is_arena {
                continue;
            }
            if !my_class.is_empty() && !r.my_class.eq_ignore_ascii_case(my_class) {
                break;
            }
            if r.won {
                if wins >= 12 {
                    break;
                }
                wins += 1;
            } else {
                if losses >= 3 {
                    break;
                }
                losses += 1;
            }
            if recent.len() < limit {
                recent.push((r.opp_class.clone(), r.won));
            }
            if wins >= 12 || losses >= 3 {
                // 若最新一局刚结束了一轮，则停止继续往前合并上一轮
                break;
            }
        }
        recent.reverse();
        (wins, losses, recent)
    }

    /// 生成供主控面板「战绩统计」页使用的聚合 JSON
    pub fn stats_json(&self, mode_filter: &str, deck_filter: &str) -> serde_json::Value {
        use serde_json::json;
        use std::collections::BTreeMap;

        let filtered: Vec<&MatchRecord> = self
            .records
            .iter()
            .filter(|r| {
                if !mode_filter.is_empty() && mode_filter != "all" {
                    let ok = match mode_filter {
                        "ranked" => r.mode == "GT_RANKED",
                        "arena" => r.mode.contains("ARENA") || r.mode == "ArenaMatch",
                        "casual" => r.mode == "GT_CASUAL",
                        _ => r.mode == mode_filter,
                    };
                    if !ok {
                        return false;
                    }
                }
                if !deck_filter.is_empty() && deck_filter != "all" {
                    let key = if !r.deck_code.is_empty() { &r.deck_code } else { &r.deck_name };
                    if key != deck_filter {
                        return false;
                    }
                }
                true
            })
            .collect();

        let total = filtered.len();
        let wins = filtered.iter().filter(|r| r.won).count();
        let losses = total.saturating_sub(wins);
        let avg_dur = if total > 0 {
            filtered.iter().map(|r| r.duration_secs).sum::<u64>() / total as u64
        } else {
            0
        };
        let mut streak: i32 = 0;
        for r in filtered.iter().rev() {
            if streak == 0 {
                streak = if r.won { 1 } else { -1 };
            } else if (streak > 0 && r.won) || (streak < 0 && !r.won) {
                streak += if r.won { 1 } else { -1 };
            } else {
                break;
            }
        }

        // 按套牌聚合
        let mut by_deck: BTreeMap<String, (String, String, String, u32, u32, u64)> = BTreeMap::new();
        for r in &self.records {
            let mode_ok = match mode_filter {
                "" | "all" => true,
                "ranked" => r.mode == "GT_RANKED",
                "arena" => r.mode.contains("ARENA") || r.mode == "ArenaMatch",
                "casual" => r.mode == "GT_CASUAL",
                _ => r.mode == mode_filter,
            };
            if !mode_ok {
                continue;
            }
            let key = if !r.deck_code.is_empty() {
                r.deck_code.clone()
            } else if !r.deck_name.is_empty() {
                r.deck_name.clone()
            } else {
                format!("{}未命名", r.my_class)
            };
            let entry = by_deck.entry(key).or_insert_with(|| {
                (r.deck_name.clone(), r.deck_code.clone(), r.my_class.clone(), 0, 0, 0)
            });
            if r.won {
                entry.3 += 1;
            } else {
                entry.4 += 1;
            }
            entry.5 += r.duration_secs;
        }
        let mut decks: Vec<_> = by_deck
            .into_iter()
            .map(|(key, (name, code, cls, w, l, dur))| {
                let n = (w + l).max(1) as u64;
                json!({
                    "key": key,
                    "name": if name.is_empty() { format!("{}套牌", cls) } else { name },
                    "code": code,
                    "class": cls,
                    "wins": w,
                    "losses": l,
                    "avg_secs": dur / n,
                })
            })
            .collect();
        decks.sort_by_key(|v| {
            let w = v["wins"].as_u64().unwrap_or(0);
            let l = v["losses"].as_u64().unwrap_or(0);
            std::cmp::Reverse(w + l)
        });

        // 按对手职业聚合
        let mut by_opp: BTreeMap<String, (u32, u32)> = BTreeMap::new();
        for r in &filtered {
            if r.opp_class.is_empty() {
                continue;
            }
            let e = by_opp.entry(r.opp_class.clone()).or_default();
            if r.won {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
        let matchups: Vec<_> = by_opp
            .into_iter()
            .map(|(cls, (w, l))| json!({ "class": cls, "wins": w, "losses": l }))
            .collect();

        let recent: Vec<&MatchRecord> = filtered.into_iter().rev().take(50).collect();

        json!({
            "total": total,
            "wins": wins,
            "losses": losses,
            "avg_secs": avg_dur,
            "streak": streak,
            "decks": decks,
            "matchups": matchups,
            "recent": recent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_deck_and_matchup_winrates() {
        let mut h = MatchHistory::default();
        let mk = |code: &str, opp: &str, won: bool| MatchRecord {
            timestamp: 1,
            mode: "GT_RANKED".into(),
            my_class: "MAGE".into(),
            opp_class: opp.into(),
            deck_name: "奥术法师".into(),
            deck_code: code.into(),
            won,
            duration_secs: 300,
        };
        h.push(mk("CODE_A", "HUNTER", true));
        h.push(mk("CODE_A", "HUNTER", true));
        h.push(mk("CODE_A", "HUNTER", false));
        h.push(mk("CODE_A", "WARRIOR", false));
        h.push(mk("CODE_B", "HUNTER", false));
        assert_eq!(h.deck_stats("CODE_A", "奥术法师", "MAGE"), (2, 2));
        assert_eq!(h.matchup_stats("CODE_A", "奥术法师", "MAGE", "HUNTER"), (2, 1));
        assert_eq!(h.summary(), (5, 2, 3));

        // 竞技场轮次统计
        let mut ah = MatchHistory::default();
        for (i, (opp, won)) in [("MAGE", true), ("HUNTER", true), ("ROGUE", false), ("WARRIOR", true)]
            .into_iter()
            .enumerate()
        {
            ah.push(MatchRecord {
                timestamp: 100 + i as i64,
                mode: "GT_ARENA".into(),
                my_class: "PALADIN".into(),
                opp_class: opp.into(),
                deck_name: String::new(),
                deck_code: String::new(),
                won,
                duration_secs: 200,
            });
        }
        let (w, l, rec) = ah.arena_session_summary("PALADIN", 5);
        assert_eq!((w, l, rec.len()), (3, 1, 4));
        assert!(ah.delete_by_timestamp(102));
        assert_eq!(ah.summary(), (3, 3, 0));
        let st = ah.stats_json("arena", "all");
        assert_eq!(st["streak"], 3);
    }
}
