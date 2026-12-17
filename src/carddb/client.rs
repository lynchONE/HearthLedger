use super::Card;
use std::{collections::HashMap, fs, path::Path};

// 仅读取安装目录的卡牌数据表。字段或压缩格式改变时放弃本次导入，保留上次成功的缓存。
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (v, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(v)
    }
    fn be(&mut self) -> Option<usize> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize)
    }
    fn le(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        let len = self.le()? as usize;
        let data = self.take((len + 3) & !3)?;
        data.get(..len)
    }
    fn chinese(&mut self) -> Option<&'a str> {
        let n = self.le()?;
        if n != 14 && n != 0 {
            return None;
        }
        let mut text = "";
        for i in 0..n {
            let v = self.string()?;
            if i == 12 {
                text = std::str::from_utf8(v).ok()?;
            }
        }
        self.take(4)?;
        Some(text)
    }
}
fn unpack(a: &[u8], raw: usize, flags: usize) -> Option<Vec<u8>> {
    if raw > 16 * 1024 * 1024 {
        return None;
    }
    match flags & 63 {
        0 if a.len() == raw => Some(a.to_vec()),
        2 | 3 => lz4_flex::block::decompress(a, raw)
            .ok()
            .filter(|v| v.len() == raw),
        _ => None,
    }
}
fn bundle(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut r = Reader(bytes.strip_prefix(b"UnityFS\0")?);
    if !(7..=8).contains(&r.be()?) {
        return None;
    }
    for _ in 0..2 {
        r.take(r.0.iter().position(|&c| c == 0)? + 1)?;
    }
    if u64::from_be_bytes(r.take(8)?.try_into().ok()?) != bytes.len() as u64 {
        return None;
    }
    let (len, raw, flags) = (r.be()?, r.be()?, r.be()?);
    if flags & 128 != 0 {
        return None;
    }
    r.take(r.0.len().wrapping_sub(bytes.len()) & 15)?;
    let table = unpack(r.take(len)?, raw, flags)?;
    let mut blocks = Reader(table.get(16..)?);
    let count = blocks.be()?;
    if flags & 512 != 0 {
        r.take(r.0.len().wrapping_sub(bytes.len()) & 15)?;
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let (size, compressed) = (blocks.be()?, blocks.be()?);
        if size + out.len() > 384 * 1024 * 1024 {
            return None;
        }
        let mode = u16::from_be_bytes(blocks.take(2)?.try_into().ok()?) as usize;
        out.extend_from_slice(&unpack(r.take(compressed)?, size, mode)?);
    }
    Some(out)
}
fn table<'a>(b: &'a [u8], name: &str, range: std::ops::RangeInclusive<u32>) -> Option<(u32, Reader<'a>)> {
    let mut sig = (name.len() as u32).to_le_bytes().to_vec();
    sig.extend_from_slice(name.as_bytes());
    sig.resize(sig.len().next_multiple_of(4), 0);
    memchr::memmem::find_iter(b, &sig).find_map(|i| {
        let mut r = Reader(b.get(i + sig.len()..)?);
        let n = r.le()?;
        range.contains(&n).then_some((n, r))
    })
}
pub fn class(v: u32) -> &'static str {
    match v {
        1 => "DEATHKNIGHT",
        2 => "DRUID",
        3 => "HUNTER",
        4 => "MAGE",
        5 => "PALADIN",
        6 => "PRIEST",
        7 => "ROGUE",
        8 => "SHAMAN",
        9 => "WARLOCK",
        10 => "WARRIOR",
        12 => "NEUTRAL",
        14 => "DEMONHUNTER",
        _ => "",
    }
}
pub fn race(v: u32) -> &'static str {
    match v {
        2 => "DRAENEI",
        11 => "UNDEAD",
        14 => "MURLOC",
        15 => "DEMON",
        17 => "MECHANICAL",
        18 => "ELEMENTAL",
        20 => "BEAST",
        21 => "TOTEM",
        23 => "PIRATE",
        24 => "DRAGON",
        26 => "ALL",
        43 => "QUILBOAR",
        92 => "NAGA",
        _ => "",
    }
}
fn parse(b: &[u8]) -> Option<Vec<Card>> {
    let (count, mut r) = table(b, "CARD", 20000..=120000)?;
    let mut cards = HashMap::with_capacity(count as usize);
    for _ in 0..count {
        let dbf_id = r.le()?;
        let id = std::str::from_utf8(r.string()?).ok()?.to_owned();
        let text = r.chinese()?.replace('_', "");
        r.take(28)?;
        let name = r.chinese()?.to_owned();
        for _ in 0..6 {
            r.chinese()?;
        }
        r.string()?;
        r.string()?;
        r.take(4)?;
        r.chinese()?;
        r.string()?;
        r.take(20)?;
        r.string()?;
        if !id.is_empty() {
            cards.insert(
                dbf_id,
                Card {
                    id,
                    dbf_id,
                    name,
                    text,
                    ..Default::default()
                },
            );
        }
    }
    let (count, mut r) = table(b, "CARD_TAG", 100000..=1500000)?;
    for _ in 0..count {
        r.take(4)?;
        let (id, tag, v, reference) = (r.le()?, r.le()?, r.le()?, r.le()?);
        r.take(4)?;
        let Some(c) = cards.get_mut(&id) else { continue };
        if reference != 0 {
            continue;
        }
        match tag {
            45 => c.health = v as i32,
            47 => c.attack = v as i32,
            48 => c.cost = v as i32,
            187 => c.durability = v as i32,
            199 => c.card_class = class(v).into(),
            200 => c.race = race(v).into(),
            202 => {
                c.card_type = match v {
                    3 => "HERO",
                    4 => "MINION",
                    5 => "SPELL",
                    6 => "ENCHANTMENT",
                    7 => "WEAPON",
                    10 => "HERO_POWER",
                    39 => "LOCATION",
                    _ => "",
                }
                .into()
            }
            203 => {
                c.rarity = match v {
                    1 => "COMMON",
                    2 => "FREE",
                    3 => "RARE",
                    4 => "EPIC",
                    5 => "LEGENDARY",
                    _ => "",
                }
                .into()
            }
            292 => c.armor = v as i32,
            321 => c.collectible = v == 1,
            2196..=2198 if v <= 3 => c.rune_cost[(tag - 2196) as usize] = v as u8,
            1440 => c.tech_level = v as i32,
            1635 => {
                c.spell_school = match v {
                    1 => "ARCANE",
                    2 => "FIRE",
                    3 => "FROST",
                    4 => "NATURE",
                    5 => "HOLY",
                    6 => "SHADOW",
                    7 => "FEL",
                    _ => "",
                }
                .into()
            }
            _ if v > 0 => {
                let mechanic = match tag {
                    190 => "TAUNT",
                    194 => "DIVINE_SHIELD",
                    197 => "CHARGE",
                    192 => "SPELLPOWER",
                    217 => "DEATHRATTLE",
                    218 => "BATTLECRY",
                    219 => "SECRET",
                    363 => "POISONOUS",
                    443 => "CHOOSE_ONE",
                    415 => "DISCOVER",
                    685 => "LIFESTEAL",
                    791 => "RUSH",
                    1085 => "REBORN",
                    _ => continue,
                };
                c.mechanics.push(mechanic.into());
            }
            _ => {}
        }
    }
    let mut list: Vec<_> = cards.into_values().collect();
    list.sort_unstable_by_key(|c| c.dbf_id);
    if !list
        .iter()
        .any(|c| c.id == "CS2_029" && c.name == "火球术" && c.cost == 4)
    {
        return None;
    }
    Some(list)
}
pub fn read(dir: &Path) -> Result<Vec<Card>, String> {
    let path = dir.join("Data/Win/dbf.unity3d");
    let input = fs::read(&path).map_err(|e| format!("读取客户端卡牌数据失败 {} {e}", path.display()))?;
    bundle(&input)
        .and_then(|b| parse(&b))
        .ok_or_else(|| "客户端卡牌数据版本不兼容，保留现有卡库".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_and_short_files_are_rejected() {
        assert!(bundle(b"UnityFS\0").is_none());
        assert!(parse(b"").is_none());
    }
    #[test]
    #[ignore = "需要本机安装炉石"]
    fn installed_cards() {
        let (p, _) = crate::ui::tracker::hearthstone_process().unwrap();
        let cards = read(&p).unwrap();
        let count = cards.iter().filter(|c| c.rune_cost != [0; 3]).count();
        eprintln!("{} records, {} rune costs", cards.len(), count);
        assert_eq!(
            cards.iter().find(|c| c.id == "TTN_850").unwrap().rune_cost,
            [0, 0, 1]
        );
        assert!(count > 100);
        for id in [
            "WW_818",
            "CORE_EDR_004_2026",
            "TTN_955",
            "TTN_955A",
            "VAC_406",
            "EX1_287",
        ] {
            let c = cards.iter().find(|c| c.id == id).unwrap();
            eprintln!("{} {} {} {:?} {}", id, c.name, c.cost, c.mechanics, c.card_type);
        }
    }
}
