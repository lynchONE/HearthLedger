//! 对手奥秘只依据公开且满足条件的事件排除。等待动作结算后再更新候选。
use crate::gamestate::{Entity, GameTracker};

#[derive(Default)]
pub struct Checks {
    pub depth: usize,
    pending: Vec<Check>,
    pub damaged: bool,
}

struct Check {
    ids: Vec<i32>,
    survivor: Option<i32>,
    excluded: Vec<&'static str>,
}

pub enum Event {
    Spell(bool),
    Minion,
    Weapon,
    Attack { minion: bool, hero: bool, shield: bool },
    Death(bool),
    HeavyHit(i32),
    HeroDamage,
    HeroPower,
    ThirdPlay,
    SecondDraw,
    AllMana,
    TurnStart,
    TurnEnd,
    FreshCard,
}

impl GameTracker {
    pub fn settle_secrets(&mut self) {
        if self.secret_checks.depth > 0 {
            return;
        }
        for check in self.secret_checks.pending.drain(..) {
            // 若另一个奥秘先触发，目标、场面、后续动作都可能已改变。
            if check
                .ids
                .iter()
                .any(|id| !self.secret_candidates.contains_key(id))
            {
                continue;
            }
            if check.survivor.is_some_and(|id| {
                !self
                    .entities
                    .get(&id)
                    .is_some_and(|e| e.zone == "PLAY" && e.remaining_health() > 0)
            }) {
                continue;
            }
            for id in check.ids {
                if let Some(s) = self.secret_candidates.get_mut(&id) {
                    if self.entities.get(&id).is_some_and(|e| !e.card_id.is_empty()) {
                        continue;
                    }
                    s.possible_names
                        .retain(|name| !check.excluded.contains(&name.as_str()));
                }
            }
        }
    }

    pub fn check_secrets(&mut self, event: Event) {
        use Event::*;
        let local = self.local_player_id;
        let opponent = 3 - local;
        if !matches!(event, TurnStart) && self.players.get(&opponent).is_some_and(|p| p.current_player) {
            return;
        }
        if matches!(event, HeroDamage) {
            self.secret_checks.damaged = true;
        }
        if self.secret_candidates.is_empty() {
            return;
        }
        let ids: Vec<_> = self
            .secret_candidates
            .keys()
            .copied()
            .filter(|id| {
                self.entities
                    .get(id)
                    .is_some_and(|e| e.controller == opponent && e.zone == "SECRET")
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let count = |owner, zone: &str, kind: &str| {
            self.entities
                .values()
                .filter(|e| {
                    e.controller == owner && e.zone == zone && (kind.is_empty() || e.card_type == kind)
                })
                .count()
        };
        let board = count(opponent, "PLAY", "MINION");
        let space = board + count(opponent, "PLAY", "LOCATION") < 7;
        let other = count(local, "PLAY", "MINION");
        let hand = count(opponent, "HAND", "");
        let mut excluded = vec![];
        let mut survivor = None;
        match event {
            Spell(target_minion) => {
                excluded.extend(["法术反制", "法反", "古神在上", "冰霜陷阱", "邪恶计谋", "折价篓"]);
                if hand < 10 {
                    excluded.push("法术共鸣");
                }
                if board > 0 {
                    excluded.push("永不屈服");
                }
                if other > 0 {
                    excluded.push("压感陷阱");
                }
                if space {
                    excluded.extend(["豹子戏法", "虚空之风传送门", "缠人处境"]);
                    if target_minion {
                        excluded.push("扰咒术");
                    }
                }
            }
            Minion => {
                excluded.extend(["异议", "爆炸符文", "变形药水", "狙击", "忏悔", "折价篓"]);
                if hand < 10 {
                    excluded.push("寒冰克隆");
                }
                if count(opponent, "HAND", "MINION") > 0 {
                    excluded.push("军备宝箱");
                }
                if other >= 3 {
                    excluded.push("神圣试炼");
                }
                if space {
                    excluded.extend(["镜像实体", "伏击", "绑架", "僵尸蜂群"]);
                }
            }
            Weapon => excluded.push("折价篓"),
            Attack { minion, hero, shield } => {
                if space {
                    excluded.push("崇高牺牲");
                }
                if minion {
                    excluded.extend(["冰冻陷阱", "公正审判", "秘法误导"]);
                }
                if hero {
                    excluded.extend(["爆炸陷阱", "寒冰护体"]);
                    if minion
                        || self.entities.values().any(|e| {
                            e.zone == "PLAY"
                                && e.card_type == "MINION"
                                && !e.dormant
                                && !e.stealth
                                && !e.immune
                        })
                    {
                        excluded.push("误导");
                    }
                    if space {
                        excluded.extend(["捕熊陷阱", "游荡怪物"]);
                    }
                    if minion {
                        excluded.extend(["蒸发", "火焰结界"]);
                        if space {
                            excluded.extend(["暗影克隆", "复仇之像"]);
                        }
                        if other >= 2 {
                            excluded.push("叛变");
                        }
                    }
                } else {
                    excluded.extend(["偷天换日", "诱骗诡计"]);
                    if !shield {
                        excluded.push("自动防御矩阵");
                    }
                    if space {
                        excluded.extend(["毒蛇陷阱", "眼镜蛇陷阱", "裂魂残像", "集群战术", "绿洲盟军"]);
                    }
                }
            }
            HeavyHit(id) => {
                survivor = Some(id);
                excluded.push("清算");
            }
            Death(played_last_turn) => {
                if played_last_turn && space {
                    excluded.push("失时往生");
                }
                if hand < 10 {
                    excluded.extend(["复制", "战术撤离", "诈死"]);
                }
                if space {
                    excluded.extend(["救赎", "轮回", "紧急机动"]);
                }
                if board > 0 {
                    excluded.push("复仇");
                }
            }
            HeroDamage => excluded.extend(["以眼还眼", "闪避"]),
            HeroPower => excluded.push("毒镖陷阱"),
            ThirdPlay => {
                excluded.extend(["隐秘的智慧", "否决动议"]);
                if space {
                    excluded.extend(["捕鼠陷阱", "迅疾救兵"]);
                }
            }
            SecondDraw => excluded.push("蕉猾诡计"),
            AllMana => excluded.push("双面生意"),
            FreshCard => {
                if hand < 10 {
                    excluded.push("艾泽里特矿脉");
                }
            }
            TurnStart => {
                excluded.push("伪证");
                if board > 0 {
                    excluded.push("争强好胜");
                    if space {
                        excluded.push("召唤结界");
                    }
                }
                if board >= 2 && space {
                    excluded.push("打开兽笼");
                }
            }
            TurnEnd => {
                if self
                    .players
                    .get(&local)
                    .is_some_and(|p| p.resources > 0 && p.available() == 0)
                    && space
                {
                    excluded.push("暗藏深意");
                }
                if other > 0 {
                    excluded.push("无穷烈焰");
                }
                if self.counts.get(&local).is_some_and(|c| c.cards_turn > 0) && hand < 10 {
                    excluded.push("抄袭");
                }
                if !self.secret_checks.damaged {
                    excluded.push("非公平游戏");
                }
            }
        }
        if !excluded.is_empty() {
            self.secret_checks.pending.push(Check {
                ids,
                excluded,
                survivor,
            });
            self.settle_secrets();
        }
    }

    pub fn secret_play(&mut self, e: &Entity, action: &str) {
        if self.turn > 0 && e.drawn_turn == self.turn {
            self.check_secrets(Event::FreshCard);
        }
        let event = match e.card_type.as_str() {
            "SPELL" => {
                let minion = action
                    .split_once("Target=")
                    .and_then(|(_, t)| crate::parser::power::extract_entity_id(t))
                    .and_then(|id| self.entities.get(&id))
                    .is_some_and(|e| e.card_type == "MINION");
                Event::Spell(minion)
            }
            "MINION" => Event::Minion,
            "WEAPON" => Event::Weapon,
            _ => return,
        };
        self.check_secrets(event);
    }
}

#[cfg(test)]
mod tests;
