//! 本地卡牌收藏库（合规无内存读取方案：支持导入 Firestone / HSReplay / HDT 导出的 JSON 收藏文件）。
use crate::carddb::CardDb;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Collection {
    /// card_id -> 总拥有数量（普通+金色+钻石+异画）
    pub owned: HashMap<String, u32>,
}

impl Collection {
    pub fn file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("collection.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = Self::file_path(data_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let owned = serde_json::from_str::<HashMap<String, u32>>(&raw).unwrap_or_default();
        Self { owned }
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
        let path = Self::file_path(data_dir);
        let json = serde_json::to_string(&self.owned).map_err(|e| format!("序列化收藏库失败: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("保存收藏库失败: {e}"))
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.owned.is_empty()
    }

    pub fn unique_count(&self) -> usize {
        self.owned.len()
    }

    pub fn owned_count(&self, card_id: &str) -> u32 {
        self.owned.get(card_id).copied().unwrap_or(0)
    }

    /// 仅在已导入收藏库时判断缺失（未导入时一律返回 false，避免误标灰）
    pub fn is_missing(&self, card_id: &str, needed: i32) -> bool {
        if self.owned.is_empty() || card_id.is_empty() || needed <= 0 {
            return false;
        }
        self.owned_count(card_id) < needed as u32
    }

    /// 解析常见收藏 JSON 格式并归一化为 `card_id -> 总数量`
    /// 支持：
    /// 1. `{"CS2_029": 2, ...}`
    /// 2. `[{"id":"CS2_029","count":1,"premiumCount":1}, ...]`（Firestone / 常见导出）
    /// 3. `[{"cardId":"...","normal":1,"golden":1,"diamond":0,"signature":0}]`
    /// 4. `{"cards": [...]}` 或 `{"collection": {"dbfId": [normal, golden, ...], ...}}`（HSReplay）
    pub fn parse_json(raw: &str, db: &CardDb) -> Result<Self, String> {
        let val: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("收藏 JSON 格式无效: {e}"))?;
        let mut owned: HashMap<String, u32> = HashMap::new();

        let add_entry = |map: &mut HashMap<String, u32>, key: &str, count: u32| {
            if count == 0 || key.is_empty() {
                return;
            }
            if let Ok(dbf) = key.parse::<u32>() {
                if let Some(c) = db.get_by_dbf_id(dbf) {
                    *map.entry(c.id.clone()).or_default() += count;
                }
            } else {
                *map.entry(key.to_string()).or_default() += count;
            }
        };

        let parse_array = |arr: &[Value], map: &mut HashMap<String, u32>| {
            for item in arr {
                let Some(obj) = item.as_object() else {
                    if let Some(pair) = item.as_array() {
                        if pair.len() >= 2 {
                            let key = pair[0]
                                .as_u64()
                                .map(|n| n.to_string())
                                .or_else(|| pair[0].as_str().map(String::from))
                                .unwrap_or_default();
                            let sum: u32 = pair[1..].iter().filter_map(|v| v.as_u64()).map(|n| n as u32).sum();
                            add_entry(map, &key, sum);
                        }
                    }
                    continue;
                };
                let key = obj
                    .get("id")
                    .or_else(|| obj.get("cardId"))
                    .or_else(|| obj.get("card_id"))
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .or_else(|| {
                        obj.get("dbfId")
                            .or_else(|| obj.get("dbf_id"))
                            .and_then(|v| v.as_u64())
                            .map(|n| n.to_string())
                    })
                    .unwrap_or_default();
                let u = |k: &str| obj.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let total = if obj.contains_key("count")
                    || obj.contains_key("premiumCount")
                    || obj.contains_key("diamondCount")
                    || obj.contains_key("signatureCount")
                {
                    u("count") + u("premiumCount") + u("diamondCount") + u("signatureCount")
                } else {
                    u("normal") + u("golden") + u("diamond") + u("signature") + u("owned")
                };
                add_entry(map, &key, total);
            }
        };

        if let Some(arr) = val.as_array() {
            parse_array(arr, &mut owned);
        } else if let Some(obj) = val.as_object() {
            if let Some(arr) = obj.get("cards").and_then(|v| v.as_array()) {
                parse_array(arr, &mut owned);
            } else if let Some(coll) = obj.get("collection") {
                if let Some(arr) = coll.as_array() {
                    parse_array(arr, &mut owned);
                } else if let Some(cmap) = coll.as_object() {
                    for (k, v) in cmap {
                        let sum = if let Some(n) = v.as_u64() {
                            n as u32
                        } else if let Some(a) = v.as_array() {
                            a.iter().filter_map(|x| x.as_u64()).map(|n| n as u32).sum()
                        } else {
                            0
                        };
                        add_entry(&mut owned, k, sum);
                    }
                }
            } else {
                for (k, v) in obj {
                    if let Some(n) = v.as_u64() {
                        add_entry(&mut owned, k, n as u32);
                    } else if let Some(a) = v.as_array() {
                        let sum: u32 = a.iter().filter_map(|x| x.as_u64()).map(|n| n as u32).sum();
                        add_entry(&mut owned, k, sum);
                    }
                }
            }
        }

        if owned.is_empty() {
            return Err("未在 JSON 中识别到任何有效卡牌收藏记录".into());
        }
        Ok(Self { owned })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_collection_formats() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let c1 = Collection::parse_json(r#"{"CS2_029":2,"EX1_284":1}"#, &db).unwrap();
        assert!(!c1.is_missing("CS2_029", 2));
        assert!(c1.is_missing("EX1_284", 2));
        assert!(c1.is_missing("CS2_032", 1));

        let c2 = Collection::parse_json(
            r#"[{"id":"CS2_029","count":1,"premiumCount":1},{"cardId":"CS2_032","normal":0,"golden":1}]"#,
            &db,
        )
        .unwrap();
        assert_eq!(c2.owned_count("CS2_029"), 2);
        assert_eq!(c2.owned_count("CS2_032"), 1);

        let empty = Collection::default();
        assert!(!empty.is_missing("ANY_CARD", 2));
    }
}
