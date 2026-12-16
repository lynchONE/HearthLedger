use crate::ai::{AdviceLevel, AiAdvice};
use crate::gamestate::{Entity, GameSnapshot};
use regex::Regex;
use std::sync::OnceLock;

/// 可用于斩杀或直伤计算的即时伤害来源
#[derive(Debug, Clone)]
struct BurstSource {
    name: String,
    cost: i32,
    damage: i32,
    is_aoe_enemy: bool,
    is_hero_only: bool,
}

/// 评估传统对战与竞技场实战局面（起手留牌 / 精确过墙斩杀 / 最优出牌与解场建议）
pub fn evaluate_match(snap: &GameSnapshot) -> AiAdvice {
    if snap.is_mulligan {
        return super::mulligan::evaluate(snap);
    }

    let spell_power: i32 = snap.my_board.iter().map(|m| m.spell_power).sum();
    let board_attack: i32 = snap
        .my_board
        .iter()
        .filter(|m| m.can_attack_hero_now())
        .map(|m| m.attack * m.remaining_attacks())
        .sum();
    let hero_weapon_atk = if snap.my_hero_atk > 0 {
        snap.my_hero_atk
    } else {
        snap.my_weapon
            .as_ref()
            .filter(|w| w.remaining_durability() > 0)
            .map(|w| w.attack)
            .unwrap_or(0)
    };

    let opp_effective_hp = snap.opp_hero_hp + snap.opp_hero_armor;
    let taunts: Vec<&Entity> = snap
        .opp_board
        .iter()
        .filter(|m| m.taunt && m.remaining_health() > 0)
        .collect();

    // 收集手牌和英雄技能中的即时直伤来源
    let has_coin = snap.my_hand.iter().any(|c| c.card_id == "GAME_005");
    let effective_mana = snap.my_mana + if has_coin { 1 } else { 0 };
    let burst_sources = collect_burst_sources(snap, spell_power);
    let max_hand_burst: i32 = best_affordable_burst(&burst_sources, effective_mana).0;

    let opp_hp_label = if snap.opp_hero_armor > 0 {
        format!("对手 {}血+{}甲", snap.opp_hero_hp, snap.opp_hero_armor)
    } else {
        format!("对手 {}血", snap.opp_hero_hp)
    };
    let mut summary = format!(
        "可用法力 {}/{} | 场攻 {} | 手牌直伤 {} | {}",
        snap.my_mana,
        snap.my_max_mana,
        board_attack + hero_weapon_atk,
        max_hand_burst,
        opp_hp_label
    );
    if spell_power > 0 {
        summary.push_str(&format!(" | 法伤+{}", spell_power));
    }

    if !snap.is_my_turn {
        let mut steps = vec![
            "当前为对手回合，请观察对手剩余费用与关键解场/返场牌。".to_string(),
            format!(
                "我方下回合预计可用法力 {}，可提前规划节奏与斩杀线。",
                (snap.my_max_mana + 1).min(10)
            ),
        ];
        if !snap.opp_secrets.is_empty() {
            steps.push(format_secret_warning(snap));
        }
        return AiAdvice {
            headline: format!("对手回合（第 {} 回合）· 记牌追踪中", snap.turn),
            level: AdviceLevel::Info,
            summary,
            steps,
            mulligan_tips: Vec::new(),
            arena_picks: Vec::new(),
            llm_status: String::new(),
            llm_analysis: String::new(),
        };
    }

    // 1. 优先执行精确过墙斩杀检测
    if let Some(lethal_steps) = find_exact_lethal(
        snap,
        &taunts,
        &burst_sources,
        hero_weapon_atk,
        effective_mana,
        has_coin,
    ) {
        let mut steps = lethal_steps;
        if !snap.opp_secrets.is_empty() {
            steps.push(format!("⚠ 斩杀前警惕敌方奥秘：{}", format_secret_names(snap)));
        }
        return AiAdvice {
            headline: format!("🔥 发现精确斩杀！可击穿对手 {} 点血甲", opp_effective_hp),
            level: AdviceLevel::Lethal,
            summary,
            steps,
            mulligan_tips: Vec::new(),
            arena_picks: Vec::new(),
            llm_status: String::new(),
            llm_analysis: String::new(),
        };
    }

    // 2. 非斩杀回合：生成最优解场 / 群解 / 满费出牌节奏建议
    let mut steps = Vec::new();
    let mut headline = format!("第 {} 回合战术建议（可用 {} 费）", snap.turn, snap.my_mana);
    let mut level = AdviceLevel::Normal;

    // 2a. 奥秘试探提示
    if !snap.opp_secrets.is_empty() {
        steps.push(format_secret_warning(snap));
    }

    // 2b. 群解 AOE 判断
    if snap.opp_board.len() >= 3 {
        if let Some(aoe) = snap
            .my_hand
            .iter()
            .find(|c| c.cost <= effective_mana && is_aoe_spell(c))
        {
            headline = format!("建议优先清场：施放【{}】({}费)", aoe.name, aoe.cost);
            level = AdviceLevel::High;
            steps.push(format!(
                "敌方铺场 {} 个随从，优先考虑使用【{}】建立卡差与场面优势。",
                snap.opp_board.len(),
                aoe.name
            ));
        }
    }

    // 2c. 高性价比随从优势交换分析
    let trade_tips = recommend_board_trades(snap);
    for t in trade_tips.into_iter().take(2) {
        steps.push(t);
    }

    // 2d. 满费出牌组合搜索（背包动态评分）
    let play_combo = recommend_hand_plays(snap, effective_mana);
    if !play_combo.is_empty() {
        let names: Vec<String> = play_combo
            .iter()
            .map(|c| format!("【{}】({}费)", c.name, c.cost))
            .collect();
        let spent: i32 = play_combo.iter().map(|c| c.cost).sum();
        if steps.len() <= 1 {
            headline = format!("推荐本回合出牌：{}", names.join(" + "));
        }
        steps.push(format!(
            "建议打满费用（共消耗 {}/{} 费）：{}",
            spent,
            snap.my_mana,
            names.join(" -> ")
        ));
    } else if !snap.my_hero_power_used && snap.my_mana >= snap.my_hero_power_cost {
        steps.push(format!(
            "手牌费用偏高或暂无理想出牌，可使用英雄技能【{}】({}费) 过渡。",
            if snap.my_hero_power_name.is_empty() {
                "英雄技能"
            } else {
                &snap.my_hero_power_name
            },
            snap.my_hero_power_cost
        ));
    }

    // 2e. 若已接近斩杀线，提示叫杀
    let total_pressure = board_attack + hero_weapon_atk + max_hand_burst;
    if opp_effective_hp > 0 && total_pressure >= opp_effective_hp - 3 && taunts.is_empty() {
        level = AdviceLevel::High;
        steps.push(format!(
            "接近斩杀线（差 {} 点伤害）：可保留手牌直伤并走脸施压，下回合叫杀！",
            (opp_effective_hp - total_pressure).max(1)
        ));
    }

    if steps.is_empty() {
        steps.push("稳健铺场并控制场面节奏，尽量打满当前法力水晶。".to_string());
    }

    AiAdvice {
        headline,
        level,
        summary,
        steps,
        mulligan_tips: Vec::new(),
        arena_picks: Vec::new(),
        llm_status: String::new(),
        llm_analysis: String::new(),
    }
}

/// 精确过墙斩杀搜索器（考虑嘲讽、圣盾、法术伤害、手牌直伤、冲锋随从、武器、幸运币与英雄技能）
fn find_exact_lethal(
    snap: &GameSnapshot,
    taunts: &[&Entity],
    burst_sources: &[BurstSource],
    hero_weapon_atk: i32,
    effective_mana: i32,
    has_coin: bool,
) -> Option<Vec<String>> {
    let target_hp = snap.opp_hero_hp + snap.opp_hero_armor;
    if target_hp <= 0 {
        return None;
    }

    // 1. 收集所有可攻击单位（按攻击力从低到高排序，方便优先用小随从破盾/补刀嘲讽）
    let mut attackers: Vec<(String, i32, bool)> = Vec::new(); // (名称, 攻击力, 是否可打脸)
    for m in &snap.my_board {
        let cnt = m.remaining_attacks();
        for _ in 0..cnt {
            attackers.push((
                format!("{}({}/{})", m.name, m.attack, m.remaining_health()),
                m.attack,
                m.can_attack_hero_now(),
            ));
        }
    }
    if hero_weapon_atk > 0 {
        attackers.push(("己方英雄武器攻击".to_string(), hero_weapon_atk, true));
    }

    // 情况 A：纯法术/直伤不依赖随从过墙直接斩杀（无视嘲讽！）
    let (pure_burst_dmg, pure_burst_used) = best_affordable_burst(burst_sources, effective_mana);
    if pure_burst_dmg >= target_hp {
        let mut steps = Vec::new();
        if has_coin {
            let need_mana: i32 = pure_burst_used.iter().map(|b| b.cost).sum();
            if need_mana > snap.my_mana {
                steps.push("先使用【幸运币】获得 +1 临时法力水晶".to_string());
            }
        }
        for b in &pure_burst_used {
            steps.push(format!(
                "使用【{}】({}费) 直伤打脸 -> 造成 {} 点伤害",
                b.name, b.cost, b.damage
            ));
        }
        steps.push(format!(
            "合计直伤 {} ≥ 对手 {} 点血甲，无视嘲讽直接斩杀！",
            pure_burst_dmg, target_hp
        ));
        return Some(steps);
    }

    // 情况 B：先清除敌方所有嘲讽墙，再剩余场攻 + 手牌直伤打脸斩杀
    // 将可用攻击单位按攻击力升序分配清嘲讽（同时支持用高性价比法术清墙）
    let mut remaining_attackers = attackers.clone();
    remaining_attackers.sort_by_key(|a| (a.2, a.1)); // 优先用不能打脸的突袭随从和低攻随从解嘲讽

    let mut remaining_burst = burst_sources.to_vec();
    let mut mana_left = effective_mana;
    let mut clear_steps = Vec::new();
    let mut wall_cleared = true;

    for taunt in taunts {
        let mut hp_need = taunt.remaining_health();
        let mut has_shield = taunt.divine_shield;

        // 若有圣盾，优先用最小攻击或 1 点直伤破盾
        if has_shield {
            if let Some(pos) = remaining_attackers.iter().position(|a| a.1 > 0) {
                let att = remaining_attackers.remove(pos);
                clear_steps.push(format!("用 {} 撞击【{}】破除圣盾", att.0, taunt.name));
                has_shield = false;
            } else if let Some(pos) = remaining_burst
                .iter()
                .position(|b| !b.is_hero_only && b.cost <= mana_left)
            {
                let b = remaining_burst.remove(pos);
                mana_left -= b.cost;
                clear_steps.push(format!("用【{}】破除【{}】的圣盾", b.name, taunt.name));
                has_shield = false;
            }
        }
        if has_shield {
            wall_cleared = false;
            break;
        }

        // 优先尝试刚好能一击击杀嘲讽的最小攻击单位
        while hp_need > 0 {
            if let Some(pos) = remaining_attackers.iter().position(|a| a.1 >= hp_need) {
                let att = remaining_attackers.remove(pos);
                clear_steps.push(format!(
                    "用 {} 击杀敌方嘲讽【{}】({}血)",
                    att.0, taunt.name, hp_need
                ));
                hp_need = 0;
            } else if let Some(pos) = remaining_attackers.iter().position(|a| a.1 > 0) {
                let att = remaining_attackers.remove(pos);
                hp_need -= att.1;
                clear_steps.push(format!(
                    "用 {} 撞击敌方嘲讽【{}】（剩余 {} 血）",
                    att.0,
                    taunt.name,
                    hp_need.max(0)
                ));
            } else if let Some(pos) = remaining_burst
                .iter()
                .position(|b| !b.is_hero_only && b.cost <= mana_left && b.damage >= hp_need)
            {
                let b = remaining_burst.remove(pos);
                mana_left -= b.cost;
                clear_steps.push(format!(
                    "用【{}】({}费 {}伤) 清除敌方嘲讽【{}】",
                    b.name, b.cost, b.damage, taunt.name
                ));
                hp_need = 0;
            } else {
                wall_cleared = false;
                break;
            }
        }
        if !wall_cleared {
            break;
        }
    }

    if !wall_cleared {
        return None;
    }

    let face_attackers: Vec<_> = remaining_attackers.into_iter().filter(|a| a.2).collect();
    let face_board_dmg: i32 = face_attackers.iter().map(|a| a.1).sum();
    let (face_burst_dmg, face_burst_used) = best_affordable_burst(&remaining_burst, mana_left);
    let total_dmg = face_board_dmg + face_burst_dmg;

    if total_dmg >= target_hp {
        let mut steps = Vec::new();
        let total_mana_used =
            effective_mana - mana_left + face_burst_used.iter().map(|b| b.cost).sum::<i32>();
        if has_coin && total_mana_used > snap.my_mana {
            steps.push("使用【幸运币】(+1 法力水晶)".to_string());
        }
        steps.extend(clear_steps);
        for att in &face_attackers {
            steps.push(format!("{} 直接攻击敌方英雄 (+{} 伤害)", att.0, att.1));
        }
        for b in &face_burst_used {
            steps.push(format!(
                "打出【{}】({}费) 补伤害 (+{} 伤害)",
                b.name, b.cost, b.damage
            ));
        }
        steps.push(format!(
            "总计输出 {} 点伤害 ≥ 对手 {} 血甲，精确斩杀！",
            total_dmg, target_hp
        ));
        return Some(steps);
    }

    None
}

/// 收集手牌和英雄技能中的即时可用伤害来源
fn collect_burst_sources(snap: &GameSnapshot, spell_power: i32) -> Vec<BurstSource> {
    let mut list = Vec::new();
    let has_beast = snap.my_board.iter().any(|m| m.race.eq_ignore_ascii_case("BEAST"));

    for c in &snap.my_hand {
        if c.card_id == "GAME_005" {
            continue;
        }
        if c.card_type == "MINION" && c.charge && c.attack > 0 {
            list.push(BurstSource {
                name: format!("{}（冲锋）", c.name),
                cost: c.cost,
                damage: c.attack,
                is_aoe_enemy: false,
                is_hero_only: false,
            });
            continue;
        }
        if let Some((base_dmg, is_aoe, can_hit_hero)) = estimate_card_direct_damage(c, has_beast) {
            if can_hit_hero && base_dmg > 0 {
                let bonus = if c.card_type == "SPELL" { spell_power } else { 0 };
                list.push(BurstSource {
                    name: c.name.clone(),
                    cost: c.cost,
                    damage: base_dmg + bonus,
                    is_aoe_enemy: is_aoe,
                    is_hero_only: false,
                });
            }
        }
    }

    // 英雄技能直伤（猎人稳固射击 2 伤、法师火冲 1 伤、恶魔猎手/德鲁伊 +1 攻）
    if !snap.my_hero_power_used {
        let (hp_dmg, hero_only) = match snap.my_class.as_str() {
            "HUNTER" => (2, true),
            "MAGE" => (1, false),
            "DEMONHUNTER" | "DRUID" => (1, false),
            _ => (0, false),
        };
        if hp_dmg > 0 {
            list.push(BurstSource {
                name: if snap.my_hero_power_name.is_empty() {
                    "英雄技能".to_string()
                } else {
                    snap.my_hero_power_name.clone()
                },
                cost: snap.my_hero_power_cost,
                damage: hp_dmg,
                is_aoe_enemy: false,
                is_hero_only: hero_only,
            });
        }
    }

    list
}

/// 估算单张牌的直接伤害（内置精准表 + 中文描述正则解析）
fn estimate_card_direct_damage(c: &Entity, has_beast: bool) -> Option<(i32, bool, bool)> {
    match c.card_id.as_str() {
        "CS2_029" | "CORE_CS2_029" => return Some((6, false, true)), // 火球术
        "CS2_024" => return Some((3, false, true)),                  // 寒冰箭
        "EX1_539" => return Some((if has_beast { 5 } else { 3 }, false, true)), // 杀戮命令
        "EX1_124" => return Some((4, false, true)),                  // 刺骨（连击按4估）
        "CS2_012" => return Some((4, true, true)),                   // 横扫
        "CS2_093" => return Some((2, true, true)),                   // 奉献
        "CS2_062" => return Some((3, true, true)),                   // 地狱烈焰
        "EX1_308" => return Some((4, false, true)),                  // 灵魂之火
        "EX1_238" => return Some((3, false, true)),                  // 闪电箭
        "RLK_708" => return Some((2, false, true)),                  // 冷酷严冬
        "SW_110" => return Some((2, false, true)),                   // 燃薪
        "CS2_189" | "CORE_CS2_189" => return Some((1, false, true)), // 精灵弓箭手
        _ => {}
    }

    let text = &c.text;
    if text.is_empty() || text.contains("对一个随从") || text.contains("敌方随从") {
        return None;
    }
    static DMG_RE: OnceLock<Regex> = OnceLock::new();
    let re = DMG_RE.get_or_init(|| Regex::new(r"造成(\d+)点伤害").unwrap());
    let cap = re.captures(text)?;
    let dmg = cap[1].parse::<i32>().ok()?;
    let is_aoe = text.contains("所有敌人") || text.contains("所有角色");
    let can_hit_hero = text.contains("造成") && !text.contains("随从造成");
    Some((dmg, is_aoe, can_hit_hero))
}

/// 0/1 背包精确求解给定法力下的最大直伤组合
fn best_affordable_burst(sources: &[BurstSource], mana: i32) -> (i32, Vec<BurstSource>) {
    let n = sources.len().min(12);
    let mut best_dmg = 0;
    let mut best_cost = i32::MAX;
    let mut best_mask = 0usize;

    for mask in 1usize..(1usize << n) {
        let mut cost = 0;
        let mut dmg = 0;
        for i in 0..n {
            if (mask & (1 << i)) != 0 {
                cost += sources[i].cost;
                if cost > mana {
                    break;
                }
                dmg += sources[i].damage;
            }
        }
        if cost <= mana && (dmg > best_dmg || (dmg == best_dmg && cost < best_cost)) {
            best_dmg = dmg;
            best_cost = cost;
            best_mask = mask;
        }
    }

    let mut chosen = Vec::new();
    for i in 0..n {
        if (best_mask & (1 << i)) != 0 {
            chosen.push(sources[i].clone());
        }
    }
    chosen.sort_by_key(|b| (b.is_aoe_enemy, b.cost));
    (best_dmg, chosen)
}

fn is_aoe_spell(c: &Entity) -> bool {
    c.card_type == "SPELL"
        && (c.text.contains("所有敌方随从") || c.text.contains("所有随从") || c.text.contains("所有敌人"))
}

fn recommend_board_trades(snap: &GameSnapshot) -> Vec<String> {
    let mut tips = Vec::new();
    for my in &snap.my_board {
        if my.remaining_attacks() <= 0 {
            continue;
        }
        // 寻找能“白吃”敌方高威胁随从（我方存活或圣盾无伤吃掉）
        for opp in &snap.opp_board {
            if opp.remaining_health() <= 0 {
                continue;
            }
            let kills_opp = my.attack >= opp.remaining_health() && !opp.divine_shield;
            let survives = my.divine_shield || my.remaining_health() > opp.attack;
            if kills_opp && survives && (opp.attack >= 2 || opp.taunt || opp.spell_power > 0) {
                tips.push(format!(
                    "优势白吃：用【{}】({}/{}) 解掉敌方【{}】({}/{})",
                    my.name,
                    my.attack,
                    my.remaining_health(),
                    opp.name,
                    opp.attack,
                    opp.remaining_health()
                ));
                break;
            }
        }
    }
    tips
}

fn recommend_hand_plays(snap: &GameSnapshot, mana: i32) -> Vec<Entity> {
    let playable: Vec<&Entity> = snap
        .my_hand
        .iter()
        .filter(|c| c.card_id != "GAME_005" && c.cost <= mana)
        .collect();
    let n = playable.len().min(10);
    let mut best_score = 0.0f32;
    let mut best_mask = 0usize;

    for mask in 1usize..(1usize << n) {
        let mut cost = 0;
        let mut score = 0.0f32;
        for i in 0..n {
            if (mask & (1 << i)) != 0 {
                let c = playable[i];
                cost += c.cost;
                if cost > mana {
                    break;
                }
                score += card_tempo_value(c, snap);
            }
        }
        if cost <= mana {
            // 鼓励高费用利用率
            score += (cost as f32) * 0.6;
            if score > best_score {
                best_score = score;
                best_mask = mask;
            }
        }
    }

    let mut chosen = Vec::new();
    for i in 0..n {
        if (best_mask & (1 << i)) != 0 {
            chosen.push(playable[i].clone());
        }
    }
    chosen.sort_by_key(|c| c.cost);
    chosen
}

fn card_tempo_value(c: &Entity, snap: &GameSnapshot) -> f32 {
    let mut v = (c.cost as f32) * 2.2 + 1.5;
    match c.card_type.as_str() {
        "MINION" => {
            v += (c.attack + c.health) as f32 * 0.45;
            if c.taunt {
                v += 1.5;
            }
            if c.divine_shield || c.rush || c.battlecry {
                v += 2.0;
            }
        }
        "WEAPON" => {
            v += (c.attack * c.durability.max(1)) as f32 * 0.65;
        }
        "SPELL" => {
            if is_aoe_spell(c) {
                v += if snap.opp_board.len() >= 3 { 8.0 } else { -3.0 };
            } else if c.text.contains("抽") || c.text.contains("发现") {
                v += if snap.my_hand.len() <= 4 { 3.5 } else { 1.0 };
            }
        }
        _ => {}
    }
    v
}

fn format_secret_names(snap: &GameSnapshot) -> String {
    snap.opp_secrets
        .iter()
        .map(|s| {
            let top: Vec<&str> = s.possible_names.iter().take(4).map(|x| x.as_str()).collect();
            top.join("/")
        })
        .collect::<Vec<_>>()
        .join("；")
}

fn format_secret_warning(snap: &GameSnapshot) -> String {
    format!(
        "奥秘警示：对手挂有 {} 个奥秘（可能为：{}），建议先用低费卡试探",
        snap.opp_secrets.len(),
        format_secret_names(snap)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carddb::CardDb;
    use crate::gamestate::GameTracker;
    use crate::logwatch::load_demo_scenario;
    use std::fs;

    #[test]
    fn test_demo_constructed_exact_lethal() {
        let tmp = std::env::temp_dir().join("hearthledger_ai_lethal_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);
        let mut tracker = GameTracker::new(Vec::new());
        load_demo_scenario("constructed", &mut tracker, &db);
        let snap = tracker.snapshot(&db);
        let advice = evaluate_match(&snap);

        assert_eq!(advice.level, AdviceLevel::Lethal);
        assert!(advice.headline.contains("精确斩杀"));
        assert!(!advice.steps.is_empty());
    }
}
