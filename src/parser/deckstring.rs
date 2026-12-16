use crate::carddb::{Card, CardDb};
use base64::Engine;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DeckEntry {
    pub card: Card,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecodedDeck {
    pub name: String,
    pub code: String,
    pub format: String,
    pub hero_class: String,
    pub hero_name: String,
    pub cards: Vec<DeckEntry>,
    pub total_cards: u32,
}

/// 解析用户粘贴的单行炉石卡组代码或包含 `### 卡组名` 的多行分享文本
pub fn parse_deck_input(input: &str, db: &CardDb) -> Result<DecodedDeck, String> {
    let mut deck_name = String::new();
    let mut code = String::new();

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("###") {
            deck_name = rest.trim().to_string();
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("AAE") || line.len() >= 16 {
            code = line.to_string();
            break;
        }
    }

    if code.is_empty() {
        return Err("未在输入文本中找到有效的炉石卡组代码（通常以 AAE 开头）".to_string());
    }
    let mut deck = decode_deckstring(&code, db)?;
    if !deck_name.is_empty() {
        deck.name = deck_name;
    }
    Ok(deck)
}

/// 解码官方 Base64 + Varint 炉石卡组代码
pub fn decode_deckstring(code: &str, db: &CardDb) -> Result<DecodedDeck, String> {
    let trimmed = code.trim();
    let raw = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|e| format!("卡组代码 Base64 解码失败: {}", e))?;

    if raw.len() < 4 {
        return Err("卡组代码长度过短，格式无效".to_string());
    }

    let mut pos = 0usize;
    let reserved = read_varint(&raw, &mut pos)?;
    if reserved != 0 {
        return Err("卡组代码保留位校验失败，不是合法的炉石卡组代码".to_string());
    }
    let version = read_varint(&raw, &mut pos)?;
    if version != 1 {
        return Err(format!("暂不支持该卡组代码版本: {}", version));
    }
    let fmt_code = read_varint(&raw, &mut pos)?;

    let mut deck = DecodedDeck {
        name: "已导入卡组".to_string(),
        code: trimmed.to_string(),
        format: match fmt_code {
            1 => "狂野模式",
            2 => "标准模式",
            3 => "经典模式",
            4 => "幻变模式",
            _ => "未知模式",
        }
        .to_string(),
        hero_class: String::new(),
        hero_name: String::new(),
        cards: Vec::new(),
        total_cards: 0,
    };

    let hero_count = read_varint(&raw, &mut pos)?;
    for _ in 0..hero_count {
        let dbf = read_varint(&raw, &mut pos)? as u32;
        if let Some(hero) = db.get_by_dbf_id(dbf) {
            deck.hero_class = hero.card_class;
            deck.hero_name = hero.name;
        }
    }

    let mut push_card = |dbf: u32, count: u32| {
        let card = db.get_by_dbf_id(dbf).unwrap_or_else(|| Card {
            id: format!("DBF_{}", dbf),
            dbf_id: dbf,
            name: format!("未知卡牌 #{}（请点击同步卡牌库）", dbf),
            card_type: "MINION".to_string(),
            ..Default::default()
        });
        deck.total_cards += count;
        deck.cards.push(DeckEntry { card, count });
    };

    // 单张卡牌列表
    let single_count = read_varint(&raw, &mut pos)?;
    for _ in 0..single_count {
        let dbf = read_varint(&raw, &mut pos)? as u32;
        push_card(dbf, 1);
    }

    // 双张卡牌列表
    let double_count = read_varint(&raw, &mut pos)?;
    for _ in 0..double_count {
        let dbf = read_varint(&raw, &mut pos)? as u32;
        push_card(dbf, 2);
    }

    // 多张卡牌列表（竞技场/乱斗）
    let multi_count = read_varint(&raw, &mut pos)?;
    for _ in 0..multi_count {
        let dbf = read_varint(&raw, &mut pos)? as u32;
        let cnt = read_varint(&raw, &mut pos)? as u32;
        push_card(dbf, cnt);
    }

    deck.cards.sort_by(|a, b| {
        a.card
            .cost
            .cmp(&b.card.cost)
            .then_with(|| a.card.name.cmp(&b.card.name))
    });
    Ok(deck)
}

/// 编码辅助函数（用于测试及竞技场套牌导出）
pub fn encode_deckstring(format_code: u64, hero_dbf: u32, cards: &[(u32, u32)]) -> String {
    let mut buf = Vec::new();
    write_varint(&mut buf, 0);
    write_varint(&mut buf, 1);
    write_varint(&mut buf, format_code);
    write_varint(&mut buf, 1);
    write_varint(&mut buf, hero_dbf as u64);

    let singles: Vec<u32> = cards.iter().filter(|(_, c)| *c == 1).map(|(d, _)| *d).collect();
    let doubles: Vec<u32> = cards.iter().filter(|(_, c)| *c == 2).map(|(d, _)| *d).collect();
    let multis: Vec<(u32, u32)> = cards.iter().filter(|(_, c)| *c > 2).copied().collect();

    write_varint(&mut buf, singles.len() as u64);
    for d in singles {
        write_varint(&mut buf, d as u64);
    }
    write_varint(&mut buf, doubles.len() as u64);
    for d in doubles {
        write_varint(&mut buf, d as u64);
    }
    write_varint(&mut buf, multis.len() as u64);
    for (d, c) in multis {
        write_varint(&mut buf, d as u64);
        write_varint(&mut buf, c as u64);
    }
    base64::engine::general_purpose::STANDARD.encode(buf)
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= buf.len() {
            return Err("卡组代码数据意外截断".to_string());
        }
        let b = buf[*pos];
        *pos += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 64 {
            return Err("卡组代码 Varint 数值溢出".to_string());
        }
    }
}

fn write_varint(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_deckstring_encode_decode() {
        let tmp = std::env::temp_dir().join("hearthledger_deck_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);

        // 构造一个法师测试卡组：1张卡雷苟斯(53002) + 2张火球术(315) + 2张寒冰箭(662) + 3张水元素(395, 竞技场)
        let code = encode_deckstring(1, 637, &[(53002, 1), (315, 2), (662, 2), (395, 3)]);
        let text = format!("### 竞技场冰火法师\n# 职业：法师\n{}\n", code);
        let decoded = parse_deck_input(&text, &db).expect("应正确解码卡组分享文本");
        assert_eq!(decoded.name, "竞技场冰火法师");
        assert_eq!(decoded.hero_class, "MAGE");
        assert_eq!(decoded.total_cards, 8);
        assert!(decoded
            .cards
            .iter()
            .any(|e| e.card.name == "火球术" && e.count == 2));
        assert!(decoded
            .cards
            .iter()
            .any(|e| e.card.name == "水元素" && e.count == 3));
    }
}
