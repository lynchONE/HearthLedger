use crate::carddb::CardDb;
use crate::config::AppConfig;
use crate::gamestate::{ArenaDraftState, BgMinionSnap, BgOpponentSnapshot, GameTracker};
use crate::parser::arena::{parse_arena_log_line, parse_decks_log_line, parse_loading_screen_line};
use crate::parser::deckstring;
use crate::parser::power::PowerParser;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

// 同一轮重新启动时，先还原已核对过的选牌，再保留之后写入日志的新增牌。
// 只保存卡牌 ID，不保存画面。原始选择序列不一致时不能套用。
#[derive(serde::Serialize, serde::Deserialize)]
struct VerifiedDraft {
    deck_id: String,
    class: String,
    logged: Vec<String>,
    actual: Vec<String>,
}

impl VerifiedDraft {
    fn restore(&self, d: &mut ArenaDraftState, db: &CardDb) {
        let ids = d.logged_ids();
        if self.deck_id.is_empty()
            || self.deck_id != d.deck_id
            || self.class != d.hero_class
            || self.logged.is_empty()
            || self.logged.len() > ids.len()
            || ids.len() - self.logged.len() + self.actual.len() > 30
            || (!d.team_clicks.is_empty()
                && (self.actual.is_empty() || self.logged.len() < d.team_clicks.len()))
        {
            return;
        }
        if !ids.starts_with(&self.logged)
            || (d.team_clicks.is_empty() && !self.actual.is_empty() && ids.starts_with(&self.actual))
        {
            return;
        }
        let Some(mut cards) = self
            .actual
            .iter()
            .map(|id| db.get_by_id(id))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        cards.extend_from_slice(&d.picked_cards[self.logged.len() - d.team_clicks.len()..]);
        d.team_clicks.clear();
        d.picked_cards = cards;
        d.recompute_curve();
    }
}

pub fn cache_verified_draft(dir: &str, d: &ArenaDraftState, actual: &[crate::carddb::Card]) {
    if d.deck_id.is_empty() || dir.is_empty() {
        return;
    }
    if !d.team_clicks.is_empty() {
        crate::opponent::forecast::remember(Path::new(dir), &d.hero_class, actual);
    }
    let path = Path::new(dir).join("arena-verified.json");
    let mut logged = d.logged_ids();
    if let Some(old) = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<VerifiedDraft>(&bytes).ok())
    {
        if d.team_clicks.is_empty()
            && !old.actual.is_empty()
            && old.deck_id == d.deck_id
            && old.class == d.hero_class
            && logged.starts_with(&old.actual)
        {
            logged.splice(..old.actual.len(), old.logged);
        }
    }
    let saved = VerifiedDraft {
        deck_id: d.deck_id.clone(),
        class: d.hero_class.clone(),
        logged,
        actual: actual.iter().map(|c| c.id.clone()).collect(),
    };
    if let Ok(bytes) = serde_json::to_vec(&saved) {
        let _ = fs::write(path, bytes);
    }
}

/// 自动生成或合并写入的官方合规 log.config 内容
pub const REQUIRED_LOG_CONFIG: &str = r#"[Power]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false
Verbose=true

[Zone]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false

[Bob]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false

[Arena]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false

[LoadingScreen]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false

[Decks]
LogLevel=1
FilePrinting=true
ConsolePrinting=false
ScreenPrinting=false
"#;

/// 推导默认的 `%LOCALAPPDATA%\Blizzard\Hearthstone\log.config` 路径
pub fn default_log_config_path() -> PathBuf {
    let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(local_app_data)
        .join("Blizzard")
        .join("Hearthstone")
        .join("log.config")
}

/// 一键检测并安全配置炉石 `log.config`（若原文件存在会先备份为 `log.config.bak`）
pub fn ensure_log_config(custom_path: &str) -> Result<String, String> {
    let path = if custom_path.trim().is_empty() {
        default_log_config_path()
    } else {
        PathBuf::from(custom_path.trim())
    };

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建炉石配置目录 {} 失败: {}", parent.display(), e))?;
    }

    if path.exists() {
        let existing = fs::read_to_string(&path).map_err(|e| format!("读取现有 log.config 失败: {}", e))?;
        let need_sections = ["[Power]", "[Arena]", "[LoadingScreen]", "[Decks]", "[Zone]"];
        let all_present =
            need_sections.iter().all(|s| existing.contains(s)) && existing.contains("Verbose=true");
        if all_present {
            return Ok(format!("炉石日志配置已是最新，无需重复修改：{}", path.display()));
        }
        let bak = path.with_extension("config.bak");
        let _ = fs::copy(&path, &bak);
    }

    fs::write(&path, REQUIRED_LOG_CONFIG)
        .map_err(|e| format!("写入 log.config 到 {} 失败: {}", path.display(), e))?;

    Ok(format!(
        "已自动配置炉石日志开关：{}（如炉石当前正在运行，请重启一次炉石客户端生效）",
        path.display()
    ))
}

/// 自动探测系统中炉石传说 Logs 根目录（优先从运行中的炉石进程获取真实路径，兼容任意自定义安装目录）
fn detect_logs_roots(cfg: &AppConfig, proc_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(proc_dir) = proc_dir {
        candidates.push(proc_dir.join("Logs"));
    }
    if !cfg.hearthstone_logs_dir.trim().is_empty() {
        candidates.push(PathBuf::from(cfg.hearthstone_logs_dir.trim()));
    }
    if !cfg.hearthstone_install_dir.trim().is_empty() {
        candidates.push(PathBuf::from(cfg.hearthstone_install_dir.trim()).join("Logs"));
    }

    let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_default();
    if !local_app_data.is_empty() {
        candidates.push(
            PathBuf::from(&local_app_data)
                .join("Blizzard")
                .join("Hearthstone")
                .join("Logs"),
        );
    }

    for drive in ["C", "D", "E", "F", "G"] {
        candidates.push(PathBuf::from(format!(
            r"{}:\Program Files (x86)\Hearthstone\Logs",
            drive
        )));
        candidates.push(PathBuf::from(format!(
            r"{}:\Program Files\Hearthstone\Logs",
            drive
        )));
        candidates.push(PathBuf::from(format!(r"{}:\Hearthstone\Logs", drive)));
        candidates.push(PathBuf::from(format!(r"{}:\Games\Hearthstone\Logs", drive)));
        candidates.push(PathBuf::from(format!(r"{}:\Battle.net\Hearthstone\Logs", drive)));
    }

    let mut dedup = Vec::new();
    for p in candidates {
        if p.exists() && p.is_dir() && !dedup.contains(&p) {
            dedup.push(p);
        }
    }
    dedup
}

/// 查找最新的炉石日志会话目录（如 `Logs\Hearthstone_2026_12_16_10_00_00` 或 `Logs\` 本身）
fn find_latest_session_dir(cfg: &AppConfig) -> Option<PathBuf> {
    let process = crate::ui::tracker::hearthstone_process();
    let started = process.as_ref().map(|(_, t)| *t).unwrap_or(std::time::UNIX_EPOCH);
    let roots = detect_logs_roots(cfg, process.as_ref().map(|(dir, _)| dir.as_path()));
    for root in roots {
        // 选用当前客户端创建的会话。竞技场大厅可能还没有 Power.log。
        let latest = fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("Hearthstone_"))
            .filter_map(|e| {
                let info = e.metadata().ok()?;
                let created = info.created().or_else(|_| info.modified()).ok()?;
                (info.is_dir() && created >= started).then(|| (created, e.path()))
            })
            .max();
        if let Some((_, dir)) = latest {
            return Some(dir);
        }
        if ["LoadingScreen.log", "Arena.log", "Power.log"]
            .iter()
            .any(|name| {
                fs::metadata(root.join(name))
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= started)
            })
        {
            return Some(root);
        }
    }
    None
}

// 从文件末尾分块找出最近对局，避免漏掉超过 512 KB 的进行中对局，或重放已结算的任务。
fn power_resume_offset(file: &mut File) -> std::io::Result<u64> {
    let len = file.seek(SeekFrom::End(0))?;
    let mut end = len;
    let mut buf = vec![0; 65536 + 128];
    while end > 0 {
        let start = end.saturating_sub(65536);
        let n = (len - start).min(buf.len() as u64) as usize;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut buf[..n])?;
        let text = String::from_utf8_lossy(&buf[..n]);
        for line in text.lines().rev() {
            if !line.contains("GameState.DebugPrintPower()") {
                continue;
            }
            if line.contains("tag=STATE value=COMPLETE") {
                return Ok(len);
            }
            if line.contains(" - CREATE_GAME") {
                // 从本块开头恢复，截断的首行由读取器跳过。
                return Ok(start);
            }
        }
        end = start;
    }
    Ok(0)
}

fn log_time(line: &str) -> &str {
    line.split_ascii_whitespace().nth(1).unwrap_or_default()
}

/// Arena.log 的大厅快照可能每种卡只列一次。仅用同一套牌 ID 的开局代码补齐数量。
#[derive(Default)]
struct ArenaDeckCodes {
    pending: Option<String>,
    codes: HashMap<String, String>,
}

impl ArenaDeckCodes {
    fn read(&mut self, line: &str) {
        if line.contains("Starting Arena Game With Deck:") {
            self.pending = Some(String::new());
        } else if let Some(id) = &mut self.pending {
            if let Some((_, value)) = line.split_once("# Deck ID:") {
                *id = value.trim().into();
            } else if let Some(code) = line
                .split_ascii_whitespace()
                .last()
                .filter(|s| s.starts_with("AAE"))
            {
                if !id.is_empty() {
                    self.codes.insert(id.clone(), code.into());
                }
                self.pending = None;
            } else if !line.contains("###") {
                self.pending = None;
            }
        }
    }

    fn previous_sessions(dir: &Path) -> Option<Vec<PathBuf>> {
        let session = dir.file_name()?.to_str()?;
        if !session.starts_with("Hearthstone_") {
            return None;
        }
        let mut previous: Vec<_> = fs::read_dir(dir.parent()?)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.as_path() < dir
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("Hearthstone_"))
            })
            .collect();
        previous.sort_unstable();
        Some(previous)
    }

    fn lookup_previous(dir: &Path, deck_id: &str) -> Option<String> {
        for path in Self::previous_sessions(dir)?.into_iter().rev() {
            let Ok(file) = File::open(path.join("Decks.log")) else {
                continue;
            };
            let mut history = Self::default();
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                history.read(&line);
            }
            if let Some(code) = history.codes.remove(deck_id) {
                return Some(code);
            }
        }
        None
    }

    // 重新进入未完成的选牌时，快照通常每种只列一次。只补回同一套牌 ID 下
    // 明确选过、且本次快照仍包含的重复牌。传奇组合里未保留的选项不会带回。
    fn restore_draft_copies(dir: &Path, draft: &mut ArenaDraftState, db: &CardDb) {
        if draft.deck_id.is_empty() || draft.picked_cards.is_empty() || draft.draft_mode != "DRAFTING" {
            return;
        }
        let Some(previous) = Self::previous_sessions(dir) else {
            return;
        };
        let mut counts = HashMap::<String, usize>::new();
        for path in previous {
            let Ok(file) = File::open(path.join("Arena.log")) else {
                continue;
            };
            let mut old = GameTracker::new(vec![]);
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if !parse_arena_log_line(&line, &mut old, db) || old.arena_draft.deck_id != draft.deck_id {
                    continue;
                }
                if line.contains("Client chooses:") {
                    if let Some(last) = old.arena_draft.picked_cards.last() {
                        if last.rarity != "LEGENDARY" {
                            *counts.entry(last.id.clone()).or_default() += 1;
                        }
                    }
                } else if line.contains("Draft deck contains card") {
                    let cards = &old.arena_draft.picked_cards;
                    if let Some(last) = cards.last() {
                        let n = cards.iter().filter(|c| c.id == last.id).count();
                        let known = counts.entry(last.id.clone()).or_default();
                        *known = (*known).max(n);
                    }
                }
            }
        }
        let mut extra = Vec::new();
        for (id, n) in counts {
            let mut present = draft.picked_cards.iter().filter(|c| c.id == id);
            let Some(card) = present.next() else {
                continue;
            };
            let missing = n.saturating_sub(1 + present.count());
            if draft.picked_cards.len() + extra.len() + missing > 30 {
                return;
            }
            extra.extend(std::iter::repeat_n(card.clone(), missing));
        }
        if !extra.is_empty() {
            extra.sort_by(|a, b| a.id.cmp(&b.id));
            draft.picked_cards.extend(extra);
            draft.recompute_curve();
        }
    }

    fn restore_counts(&mut self, dir: &Path, tracker: &mut GameTracker, db: &CardDb) {
        let draft = &mut tracker.arena_draft;
        if draft.deck_id.is_empty()
            || draft.draft_mode != "ACTIVE_DRAFT_DECK"
            || draft.picked_cards.len() >= 30
        {
            return;
        }
        let code = self
            .codes
            .entry(draft.deck_id.clone())
            .or_insert_with(|| Self::lookup_previous(dir, &draft.deck_id).unwrap_or_default());
        let Ok(deck) = deckstring::decode_deckstring(code, db) else {
            return;
        };
        if deck.total_cards != 30
            || deck
                .cards
                .iter()
                .any(|entry| entry.count > 30 || entry.card.id.starts_with("DBF_"))
            || !draft
                .picked_cards
                .iter()
                .all(|c| deck.cards.iter().any(|entry| c.id == entry.card.id))
        {
            return;
        }
        draft.picked_cards = deck
            .cards
            .into_iter()
            .flat_map(|entry| std::iter::repeat_n(entry.card, entry.count as usize))
            .collect();
        draft.recompute_curve();
        if tracker.mode == crate::gamestate::GameMode::ArenaDraft {
            tracker.mode_detail = format!("竞技场大厅 · {}套牌 (30张)", draft.hero_name);
        }
    }
}

/// 同一套牌的完整代码扣掉 26 次普通选牌，剩下的四张里必须有且仅有一张点选过的传说。
/// 只读近期 Arena.log、Decks.log，不把缺失的普通选择当作团队牌。
pub fn learn_arena_teams(cfg: &AppConfig, db: &CardDb) {
    let Some(dir) = find_latest_session_dir(cfg) else {
        return;
    };
    learn_from_sessions(&dir, Path::new(&cfg.data_dir), db);
}
fn learn_from_sessions(dir: &Path, root: &Path, db: &CardDb) {
    let mut sessions = ArenaDeckCodes::previous_sessions(dir).unwrap_or_default();
    sessions.push(dir.to_owned());
    let mut codes = ArenaDeckCodes::default();
    let mut choices: HashMap<String, Vec<String>> = HashMap::new();
    for session in sessions.into_iter().rev().take(24) {
        let recent = |p: &Path| {
            p.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|v| v.elapsed().ok())
                .is_some_and(|d| d.as_secs() < 14 * 86400)
        };
        if !recent(&session.join("Arena.log")) {
            continue;
        }
        if let Ok(file) = File::open(session.join("Decks.log")) {
            codes.pending = None;
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                codes.read(&line);
            }
        }
        let Ok(file) = File::open(session.join("Arena.log")) else {
            continue;
        };
        let mut current = None;
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if line.contains("DraftManager.OnBegin") {
                current = line.rsplit_once("ID:").map(|(_, id)| id.trim().to_owned());
            } else if line.contains("SetDraftMode") && !line.ends_with("DRAFTING") {
                current = None;
            } else if line.contains("Client chooses:") {
                if let (Some(deck), Some((_, id))) = (&current, line.rsplit_once('(')) {
                    if let Some(id) = id.trim().strip_suffix(')').filter(|k| !k.starts_with("HERO_")) {
                        choices.entry(deck.clone()).or_default().push(id.into());
                    }
                }
            }
        }
    }
    for (id, picks) in choices {
        let Some(code) = codes.codes.get(&id) else {
            continue;
        };
        let Ok(deck) = deckstring::decode_deckstring(code, db) else {
            continue;
        };
        if deck.total_cards != 30
            || picks.len() < 27
            || deck
                .cards
                .iter()
                .any(|e| e.count > 30 || e.card.id.starts_with("DBF_"))
        {
            continue;
        }
        let (clicks, normal) = picks.split_at(picks.len() - 26);
        if !clicks
            .iter()
            .all(|id| db.get_by_id(id).is_some_and(|c| c.rarity == "LEGENDARY"))
        {
            continue;
        }
        let mut left: Vec<_> = deck
            .cards
            .into_iter()
            .flat_map(|c| std::iter::repeat_n(c.card, c.count as usize))
            .collect();
        for pick in normal {
            if let Some(index) = left.iter().position(|c| &c.id == pick) {
                left.swap_remove(index);
            }
        }
        if left.len() == 4
            && left
                .iter()
                .any(|c| c.rarity == "LEGENDARY" && clicks.contains(&c.id))
        {
            crate::opponent::forecast::remember(root, &deck.hero_class, &left);
        }
    }
}

/// 跨会话轻量增量日志监听器（极低 CPU 与内存，支持重启炉石后自动切新目录）
pub struct LogWatcher {
    current_session_dir: Option<PathBuf>,
    offsets: HashMap<String, u64>,
    power_parser: PowerParser,
    arena_codes: ArenaDeckCodes,
}

impl LogWatcher {
    pub fn new() -> Self {
        Self {
            current_session_dir: None,
            offsets: HashMap::new(),
            power_parser: PowerParser::new(),
            arena_codes: ArenaDeckCodes::default(),
        }
    }

    /// 轮询读取所有活跃日志的新增行，若有状态变化返回 true
    pub fn poll(&mut self, cfg: &AppConfig, tracker: &mut GameTracker, db: &CardDb) -> bool {
        if self.current_session_dir.is_none() {
            let Some(dir) = find_latest_session_dir(cfg) else {
                let message = "等待当前炉石日志，请检查日志开关，配置后需重启游戏";
                let changed = tracker.log_status != message;
                tracker.log_status = message.into();
                return changed;
            };
            self.current_session_dir = Some(dir);
        }
        let dir = self.current_session_dir.clone().unwrap();
        let changed = self.poll_dir(&dir, tracker, db);
        if changed && tracker.arena_draft.draft_mode == "DRAFTING" && !tracker.arena_draft.deck_id.is_empty()
        {
            let path = Path::new(&cfg.data_dir).join("arena-verified.json");
            if let Some(saved) = fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<VerifiedDraft>(&bytes).ok())
            {
                saved.restore(&mut tracker.arena_draft, db);
            }
        }
        changed
    }

    fn poll_dir(&mut self, dir: &Path, tracker: &mut GameTracker, db: &CardDb) -> bool {
        let initial = self.offsets.is_empty();
        if initial {
            tracker.log_status = format!("已连接炉石实时日志：{}", dir.display());
            let offset = File::open(dir.join("Power.log"))
                .and_then(|mut f| power_resume_offset(&mut f))
                .unwrap_or(0);
            self.offsets.insert("Power.log".into(), offset);
        }
        let mut events = Vec::new();
        for name in ["LoadingScreen.log", "Decks.log", "Arena.log", "Power.log"] {
            if let Ok(mut lines) = self.read_new_lines(&dir.join(name), name) {
                if name == "Power.log" && initial {
                    let start = lines
                        .iter()
                        .rposition(|l| l.contains("GameState.DebugPrintPower() - CREATE_GAME"))
                        .unwrap_or(lines.len());
                    lines.drain(..start);
                }
                events.extend(lines.into_iter().map(|line| (name, line)));
            }
        }
        if events.is_empty() {
            return initial;
        }
        // 跨文件按时间合并，保留相同时间戳下的原始牌序。以会话开始时刻为跨午夜分界。
        let anchor = dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("Hearthstone_")?.get(11..))
            .unwrap_or("")
            .replace('_', ":");
        events.sort_by(|a, b| {
            let key = |time: &str| time < anchor.as_str();
            let (a, b) = (log_time(&a.1), log_time(&b.1));
            key(a).cmp(&key(b)).then(a.cmp(b))
        });
        let check_deck = events
            .iter()
            .any(|(name, _)| matches!(*name, "Arena.log" | "Decks.log"));
        let quests = initial.then(|| (tracker.quests.clone(), tracker.quests_dirty));
        let mut changed = initial;
        for (name, line) in events {
            changed |= match name {
                "Power.log" => self.power_parser.parse_line(&line, tracker, db),
                "Arena.log" => {
                    let changed = parse_arena_log_line(&line, tracker, db);
                    if changed && line.contains("SetDraftMode") && line.contains("DRAFTING") {
                        ArenaDeckCodes::restore_draft_copies(dir, &mut tracker.arena_draft, db);
                    }
                    changed
                }
                "LoadingScreen.log" => parse_loading_screen_line(&line, tracker),
                "Decks.log" => {
                    self.arena_codes.read(&line);
                    parse_decks_log_line(&line, tracker, db)
                }
                _ => false,
            };
        }
        if check_deck {
            self.arena_codes.restore_counts(dir, tracker, db);
        }
        if let Some((items, dirty)) = quests {
            tracker.quests = items;
            tracker.quests_dirty = dirty;
        }
        changed
    }

    /// 增量读取新行（直接通过 Seek 探测真实流长度，绕过 Windows NTFS 对活跃日志返回 metadata().len() == 0 的坑）
    fn read_new_lines(&mut self, path: &Path, key: &str) -> Result<Vec<String>, String> {
        let mut file = File::open(path).map_err(|e| format!("打开日志失败: {}", e))?;
        let real_len = file
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("探测日志真实长度失败: {}", e))?;

        let offset = self.offsets.entry(key.to_string()).or_insert(0);
        if real_len < *offset {
            *offset = 0;
        }
        if real_len == *offset {
            return Ok(Vec::new());
        }

        file.seek(SeekFrom::Start(*offset))
            .map_err(|e| format!("定位日志偏移失败: {}", e))?;

        let mut reader = BufReader::new(file);
        let mut lines = Vec::new();
        let mut buf = Vec::new();
        while let Ok(n) = reader.read_until(b'\n', &mut buf) {
            if n == 0 || !buf.ends_with(b"\n") {
                break;
            }
            *offset += n as u64;
            if let Ok(line) = std::str::from_utf8(&buf) {
                if key != "Power.log"
                    || line.contains("GameState.DebugPrint")
                    || line.contains("GameState.SendChoices() - id=")
                {
                    lines.push(line.trim_end().to_string());
                }
            }
            buf.clear();
        }
        Ok(lines)
    }
}

/// 加载内置三大模式仿真演示数据（无需启动炉石，立即可预览记牌器效果）
pub fn load_demo_scenario(scenario: &str, tracker: &mut GameTracker, db: &CardDb) {
    match scenario {
        "arena_draft" => {
            tracker.is_demo = true;
            tracker.reset_arena_draft("MAGE");
            let picked_ids = [
                "CS2_029", "CS2_023", "CS2_032", "CS2_033", "CS2_179", "CS2_200", "EX1_284", "GVG_096",
                "UNG_072", "EX1_556", "EX1_583", "EX1_019", "CS2_189",
            ];
            for cid in picked_ids {
                if let Some(c) = db.get_by_id(cid) {
                    tracker.pick_arena_card(c);
                }
            }
            let choices: Vec<_> = ["CS2_024", "CS2_182", "DAL_609"]
                .iter()
                .filter_map(|id| db.get_by_id(id))
                .collect();
            tracker.set_arena_choices(
                "MAGE",
                choices,
                "演示模式 · 第 14 抓（查看选取率与费用曲线）".to_string(),
            );
            tracker.log_status = "演示模式：竞技场 3 选 1 选牌工作台".to_string();
        }
        "battlegrounds" => {
            tracker.is_demo = true;
            tracker.reset_match();
            let mut parser = PowerParser::new();
            let lines = [
                "D 10:10:00.000 GameState.DebugPrintPower() - CREATE_GAME",
                "D 10:10:00.000 GameState.DebugPrintPower() -     GameEntity EntityID=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=TURN value=8",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=STEP value=MAIN_ACTION",
                "D 10:10:00.000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=64",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=RESOURCES value=10",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=CURRENT_PLAYER value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=PLAYER_TECH_LEVEL value=4",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=PLAYER_TRIPLES value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
                "D 10:10:00.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=66",
                "D 10:10:00.000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
                "D 10:10:00.000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=酒馆指挥官",
                "D 10:10:00.000 GameState.DebugPrintGame() - PlayerID=2, PlayerName=调酒师鲍勃",
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=阿莱克丝塔萨 id=64 zone=PLAY zonePos=0 cardId=TB_BaconShop_HERO_16 player=1] CardID=TB_BaconShop_HERO_16",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=30",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=DAMAGE value=8",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ARMOR value=6",
                // 我方战棋阵容（偏向机械圣盾 + 对子三连机会）
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=偏折机器人 id=101 zone=PLAY zonePos=1 cardId=BGS_032 player=1] CardID=BGS_032",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ATK value=16",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=12",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=DIVINE_SHIELD value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=偏折机器人 id=102 zone=PLAY zonePos=2 cardId=BGS_032 player=1] CardID=BGS_032",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ATK value=11",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=9",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=DIVINE_SHIELD value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=载人收割机 id=103 zone=PLAY zonePos=3 cardId=GVG_096 player=1] CardID=GVG_096",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=3",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ATK value=10",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=10",
                // 酒馆商店里刷出第三张偏折机器人+ 铜须
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=偏折机器人 id=201 zone=PLAY zonePos=1 cardId=BGS_032 player=2] CardID=BGS_032",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:10:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=布莱恩·铜须 id=202 zone=PLAY zonePos=2 cardId=BG_LOE_077 player=2] CardID=BG_LOE_077",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:10:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
            ];
            for l in lines {
                parser.parse_line(l, tracker, db);
            }
            // 填充 2 位历史交战战棋对手快照
            tracker.bg_opponents.insert(
                "TB_BaconShop_HERO_41".to_string(),
                BgOpponentSnapshot {
                    hero_card_id: "TB_BaconShop_HERO_41".to_string(),
                    hero_name: "雷诺·杰克逊".to_string(),
                    health: 24,
                    armor: 4,
                    tech_level: 5,
                    triples: 2,
                    last_seen_turn: 7,
                    dominant_tribe: "亡灵".to_string(),
                    estimated_power: 118,
                    last_board: vec![
                        BgMinionSnap {
                            card_id: "BG25_008".to_string(),
                            name: "永恒召唤者".to_string(),
                            attack: 22,
                            health: 12,
                            tech_level: 6,
                            race: "UNDEAD".to_string(),
                            keywords: vec!["复生".to_string(), "亡语".to_string()],
                        },
                        BgMinionSnap {
                            card_id: "BG26_888".to_string(),
                            name: "提图斯·瑞文戴尔".to_string(),
                            attack: 4,
                            health: 14,
                            tech_level: 5,
                            race: String::new(),
                            keywords: vec![],
                        },
                    ],
                },
            );
            tracker.bg_opponents.insert(
                "TB_BaconShop_HERO_36".to_string(),
                BgOpponentSnapshot {
                    hero_card_id: "TB_BaconShop_HERO_36".to_string(),
                    hero_name: "布莱恩·铜须".to_string(),
                    health: 19,
                    armor: 0,
                    tech_level: 4,
                    triples: 1,
                    last_seen_turn: 6,
                    dominant_tribe: "龙".to_string(),
                    estimated_power: 92,
                    last_board: vec![BgMinionSnap {
                        card_id: "BGS_041".to_string(),
                        name: "奥术助手卡雷苟斯".to_string(),
                        attack: 14,
                        health: 22,
                        tech_level: 6,
                        race: "DRAGON".to_string(),
                        keywords: vec![],
                    }],
                },
            );
            tracker.bg_current_opponent_name = "雷诺·杰克逊".to_string();
            tracker.log_status = "演示模式：酒馆战棋第 8 回合（4 本机械阵容）".to_string();
        }
        _ => {
            // 默认：传统/竞技场实战记牌演示
            tracker.is_demo = true;
            tracker.reset_match();
            let demo_code = deckstring::encode_deckstring(
                2,
                637,
                &[
                    (315, 2),   // 火球术 x2
                    (662, 2),   // 寒冰箭 x2
                    (555, 2),   // 奥术智慧 x2
                    (1004, 1),  // 烈焰风暴
                    (395, 2),   // 水元素 x2
                    (825, 2),   // 碧蓝幼龙 x2
                    (389, 2),   // 精灵弓箭手 x2
                    (635, 2),   // 森金持盾卫士 x2
                    (53002, 1), // 卡雷苟斯
                    (41153, 2), // 秘法学家 x2
                    (113, 2),   // 法术反制 x2
                ],
            );
            if let Ok(deck) = deckstring::decode_deckstring(&demo_code, db) {
                tracker.apply_imported_deck(&deck);
                tracker.imported_deck_name = "演示卡组 · 竞技场节奏法".to_string();
            }

            let mut parser = PowerParser::new();
            let lines = [
                "D 10:05:00.000 GameState.DebugPrintPower() - CREATE_GAME",
                "D 10:05:00.000 GameState.DebugPrintPower() -     GameEntity EntityID=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=TURN value=7",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=STEP value=MAIN_ACTION",
                "D 10:05:00.000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=64",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=RESOURCES value=7",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=CURRENT_PLAYER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=66",
                "D 10:05:00.000 GameState.DebugPrintPower() -         tag=RESOURCES value=6",
                "D 10:05:00.000 GameState.DebugPrintGame() - GameType=GT_ARENA",
                "D 10:05:00.000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=我的战网ID",
                "D 10:05:00.000 GameState.DebugPrintGame() - PlayerID=2, PlayerName=天梯对手",
                // 双方英雄
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=吉安娜 id=64 zone=PLAY zonePos=0 cardId=HERO_08 player=1] CardID=HERO_08",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=30",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=DAMAGE value=11",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=火焰冲击 id=65 zone=PLAY zonePos=0 cardId=HERO_08bp player=1] CardID=HERO_08bp",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=COST value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=吉安娜 id=66 zone=PLAY zonePos=0 cardId=HERO_08 player=2] CardID=HERO_08",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=HEALTH value=30",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=DAMAGE value=16",
                // 我方场面：水元素(3/6) + 碧蓝幼龙(4/5, 法伤+1)
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=水元素 id=20 zone=PLAY zonePos=1 cardId=CS2_033 player=1] CardID=CS2_033",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=碧蓝幼龙 id=21 zone=PLAY zonePos=2 cardId=EX1_284 player=1] CardID=EX1_284",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=SPELLPOWER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=水元素 id=20 zone=HAND zonePos=1 cardId=CS2_033 player=1] EffectCardId=",
                "D 10:05:00.000 GameState.DebugPrintPower() - BLOCK_END",
                "D 10:05:00.000 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=碧蓝幼龙 id=21 zone=HAND zonePos=2 cardId=EX1_284 player=1] EffectCardId=",
                "D 10:05:00.000 GameState.DebugPrintPower() - BLOCK_END",
                // 我方手牌：火球术(4费6伤->法伤+1=7伤)、寒冰箭(2费3伤->法伤+1=4伤)、精灵弓箭手(1费战吼1伤)、烈焰风暴(7费)
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=火球术 id=30 zone=HAND zonePos=1 cardId=CS2_029 player=1] CardID=CS2_029",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=寒冰箭 id=31 zone=HAND zonePos=2 cardId=CS2_024 player=1] CardID=CS2_024",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=精灵弓箭手 id=32 zone=HAND zonePos=3 cardId=CS2_189 player=1] CardID=CS2_189",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=3",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=烈焰风暴 id=33 zone=HAND zonePos=4 cardId=CS2_032 player=1] CardID=CS2_032",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=4",
                // 对手场面：森金持盾卫士(3/5 嘲讽, 已受伤 2 点剩 3 血) + 对手已用过奥术智慧、寒冰箭 + 挂 1 个未触发奥秘
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=森金持盾卫士 id=40 zone=PLAY zonePos=1 cardId=CS2_179 player=2] CardID=CS2_179",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=TAUNT value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=DAMAGE value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=奥术智慧 id=41 zone=GRAVEYARD zonePos=0 cardId=CS2_023 player=2] CardID=CS2_023",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=GRAVEYARD",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=寒冰箭 id=42 zone=GRAVEYARD zonePos=0 cardId=CS2_024 player=2] CardID=CS2_024",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=GRAVEYARD",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=45 CardID=",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CLASS value=MAGE",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=SECRET value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=SECRET",
                // 对手手牌 3 张
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
                "D 10:05:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=51 CardID=",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
                "D 10:05:00.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
            ];
            for l in lines {
                parser.parse_line(l, tracker, db);
            }
            for payload in [
                "FULL_ENTITY - Creating ID=70 CardID=DAL_060",
                "tag=CONTROLLER value=2",
                "FULL_ENTITY - Creating ID=71 CardID=TTN_454",
                "tag=CONTROLLER value=1",
                "FULL_ENTITY - Creating ID=72 CardID=BOT_511t",
                "tag=ZONE value=DECK",
                "tag=CONTROLLER value=1",
                "tag=CREATOR value=70",
                "FULL_ENTITY - Creating ID=73 CardID=TTN_450t3",
                "tag=ZONE value=DECK",
                "tag=CONTROLLER value=2",
                "tag=CREATOR value=71",
                "FULL_ENTITY - Creating ID=74 CardID=TTN_450t",
                "tag=ZONE value=DECK",
                "tag=CONTROLLER value=2",
                "tag=CREATOR value=71",
                "TAG_CHANGE Entity=74 tag=ZONE value=HAND",
                "BLOCK_START BlockType=TRIGGER Entity=74 TriggerKeyword=CASTS_WHEN_DRAWN",
                "TAG_CHANGE Entity=74 tag=ZONE value=SETASIDE",
                "BLOCK_END",
                "TAG_CHANGE Entity=2 tag=2898 value=2",
            ] {
                parser.parse_line(&format!("GameState.DebugPrintPower() - {payload}"), tracker, db);
            }
            tracker.log_status = "演示模式：我方牌库有炸弹，对手已触发鲜血疫病，仍有冰霜疫病。".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "指定本机近期炉石日志会话"]
    fn arena_teams_replay() {
        let path = std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap();
        let db = CardDb::new(Path::new("target/release/data"));
        let root = Path::new("target").join(format!("team-replay-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        learn_from_sessions(Path::new(&path).parent().unwrap(), &root, &db);
        let data = fs::read_to_string(root.join("arena-teams-37.json")).unwrap();
        eprintln!("{data}");
        assert!(data.contains("WW_375"));
    }
    #[test]
    fn verified_bundle_only_replaces_matching_draft_prefix() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let saved = VerifiedDraft {
            deck_id: "42".into(),
            class: "MAGE".into(),
            logged: vec!["CS2_029".into()],
            actual: vec!["CS2_024".into(), "CS2_024".into()],
        };
        let mut state = ArenaDraftState {
            deck_id: "41".into(),
            hero_class: "MAGE".into(),
            picked_cards: vec![db.get_by_id("CS2_029").unwrap(), db.get_by_id("CS2_032").unwrap()],
            ..Default::default()
        };
        saved.restore(&mut state, &db);
        assert_eq!(state.picked_cards.len(), 2);
        state.deck_id = "42".into();
        saved.restore(&mut state, &db);
        saved.restore(&mut state, &db);
        assert_eq!(
            state
                .picked_cards
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["CS2_024", "CS2_024", "CS2_032"]
        );
    }
    use crate::gamestate::GameMode;
    use std::io::Write;

    #[test]
    fn confirmed_empty_team_preview_preserves_later_picks() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let saved = VerifiedDraft {
            deck_id: "84".into(),
            class: "MAGE".into(),
            logged: vec!["DAL_609".into(), "DAL_609".into()],
            actual: vec![],
        };
        let mut d = ArenaDraftState {
            deck_id: "84".into(),
            hero_class: "MAGE".into(),
            picked_cards: vec![db.get_by_id("DAL_609").unwrap(); 2],
            ..Default::default()
        };
        d.picked_cards.push(db.get_by_id("CS2_029").unwrap());
        saved.restore(&mut d, &db);
        assert_eq!(d.picked_cards.len(), 1);
        assert_eq!(d.picked_cards[0].id, "CS2_029");
    }

    #[test]
    fn confirmed_team_replaces_only_opening_clicks_on_restart() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut d = ArenaDraftState {
            deck_id: "84".into(),
            hero_class: "MAGE".into(),
            team_clicks: vec!["DAL_609".into(); 6],
            ..Default::default()
        };
        let actual = ["CS2_024", "CS2_023", "CS2_029", "DAL_609"];
        let mut saved = VerifiedDraft {
            deck_id: "84".into(),
            class: "MAGE".into(),
            logged: d.logged_ids(),
            actual: vec![],
        };
        saved.restore(&mut d, &db);
        assert_eq!(d.team_clicks.len(), 6);
        d.picked_cards.push(db.get_by_id("CS2_029").unwrap());
        saved.actual = actual.iter().map(|s| s.to_string()).collect();
        saved.restore(&mut d, &db);
        saved.restore(&mut d, &db);
        assert!(d.team_clicks.is_empty());
        assert_eq!(
            d.logged_ids(),
            ["CS2_024", "CS2_023", "CS2_029", "DAL_609", "CS2_029"]
        );
        assert_eq!(d.pick_number, 6);
    }

    #[test]
    fn resume_draft_restores_repeats_before_new_selections() {
        let root = std::env::temp_dir().join(format!("bt-copies-{}", std::process::id()));
        let prev = root.join("Hearthstone_2026_01_01_12_00_00");
        let dir = root.join("Hearthstone_2026_01_01_14_00_00");
        fs::create_dir_all(&prev).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let db = CardDb::new(&root);
        let pick = "D 12:01:01 Client chooses: 火球术 (CS2_029)\n";
        fs::write(prev.join("Arena.log"),format!("D 12:00:00 DraftManager.OnBegin - Got new draft deck with ID: 12\n{pick}{pick}D 12:02:00 Client chooses: 其他牌 (CS2_032)\nD 12:03:00 DraftManager.OnBegin - Got new draft deck with ID: 123\n{pick}")).unwrap();
        fs::write(dir.join("Arena.log"),"D 14:00:00 DraftManager.OnChoicesAndContents - Draft Deck ID: 12, Hero Card = HERO_08\nD 14:00:00 Draft deck contains card CS2_029\nD 14:00:00 SetDraftMode - DRAFTING\nD 14:00:01 Client chooses: 火球术 (CS2_029)\n").unwrap();
        let mut tr = GameTracker::new(vec![]);
        LogWatcher::new().poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.arena_draft.picked_cards.len(), 3);
        assert!(tr.arena_draft.picked_cards.iter().all(|c| c.id == "CS2_029"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lobby_replay_counts_copies_and_follows_scene_and_new_picks() {
        let root = std::env::temp_dir().join(format!("bt-arena-{}", std::process::id()));
        let earlier = root.join("Hearthstone_2026_01_01_13_00_00");
        let dir = root.join("Hearthstone_2026_01_02_13_00_00");
        fs::create_dir_all(&earlier).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let db = CardDb::new(&root);
        let mut tr = GameTracker::new(vec![]);
        let mut watcher = LogWatcher::new();
        let code = deckstring::encode_deckstring(1, 637, &[(315, 2), (662, 28)]);
        fs::write(
            earlier.join("Decks.log"),
            format!("Starting Arena Game With Deck:\n###\n# Deck ID: 77\n{code}\n"),
        )
        .unwrap();
        let card = db.get_by_dbf_id(315).unwrap();
        let list = format!("D 13:10:01 DraftManager.OnChoicesAndContents - Draft Deck ID: 77, Hero Card = HERO_08\nD 13:10:01 Draft deck contains card {}\nD 13:10:01 SetDraftMode - ACTIVE_DRAFT_DECK\n",card.id);
        fs::write(dir.join("Arena.log"), list.repeat(2)).unwrap();
        fs::write(dir.join("LoadingScreen.log"), "D 13:10:03 currMode=DRAFT\n").unwrap();
        assert!(watcher.poll_dir(&dir, &mut tr, &db));
        let snap = tr.snapshot(&db);
        assert_eq!(snap.mode, GameMode::ArenaDraft);
        assert_eq!(snap.my_deck_count, 30);
        assert_eq!(
            snap.my_deck_remaining
                .iter()
                .find(|c| c.card_id == card.id)
                .unwrap()
                .remaining,
            2
        );
        assert!(!watcher.poll_dir(&dir, &mut tr, &db));
        let append = |name: &str, data: &str| {
            let mut file = fs::OpenOptions::new().append(true).open(dir.join(name)).unwrap();
            file.write_all(data.as_bytes()).unwrap();
        };
        append("LoadingScreen.log", "D 13:11:00 currMode=HUB\n");
        watcher.poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.mode, GameMode::Idle);
        let mut restarted = LogWatcher::new();
        restarted.poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.mode, GameMode::Idle);
        append("Arena.log","D 13:12:01 SetDraftMode - NO_ACTIVE_DRAFT\nD 13:12:02 DraftManager.OnBegin - Got new draft deck with ID: 88\nD 13:12:03 Client chooses: 英雄 (HERO_06)\nD 13:12:04 Client chooses: 火球术 (CS2_029)\nD 13:12:06 Client chooses: 火球");
        restarted.poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.arena_draft.deck_id, "88");
        assert_eq!(tr.snapshot(&db).my_deck_count, 1);
        append("Arena.log", "术 (CS2_029)\n");
        restarted.poll_dir(&dir, &mut tr, &db);
        let snap = tr.snapshot(&db);
        assert_eq!(snap.my_class, "DRUID");
        assert_eq!(snap.my_deck_count, 2);
        assert_eq!(snap.my_deck_remaining.len(), 1);
        append("Arena.log", "D 13:12:07 SetDraftMode - IN_REWARDS\n");
        append("LoadingScreen.log", "D 13:12:09 currMode=DRAFT\n");
        restarted.poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.mode, GameMode::Idle);
        assert!(tr.arena_draft.picked_cards.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ranked_queue_uses_only_matching_deck_then_restores_manual_deck() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        let code = deckstring::encode_deckstring(
            2,
            637,
            &[(315, 2), (662, 2), (555, 2), (395, 2), (825, 2), (389, 2)],
        );
        tr.imported_deck_name = "手动套牌".into();
        for line in [
            "I 10:00:00 Finding Game With Deck:",
            "I 10:00:00 ### 法师",
            "I 10:00:00 # Deck ID: 11",
            &format!("I 10:00:00 {code}"),
        ] {
            parse_decks_log_line(line, &mut tr, &db);
        }
        tr.reset_match();
        let snap = tr.snapshot(&db);
        assert_eq!(snap.my_deck_name, "法师");
        assert_eq!(snap.my_deck_count, 12);
        tr.reset_match();
        assert_eq!(tr.snapshot(&db).my_deck_name, "手动套牌");
    }

    #[test]
    #[ignore = "需要本机日志目录和官方卡库"]
    fn replay_installed_match() {
        let dir = PathBuf::from(std::env::var("HEARTHLEDGER_REPLAY_DIR").unwrap());
        let db = CardDb::new(Path::new("target/release/data"));
        let mut tr = GameTracker::new(vec![]);
        let mut watcher = LogWatcher::new();
        watcher.poll_dir(&dir, &mut tr, &db);
        let snap = tr.snapshot(&db);
        let sum = snap.my_deck_remaining.iter().map(|c| c.remaining).sum::<i32>();
        let played = snap.my_played_cards.iter().map(|c| c.total).sum::<i32>();
        println!(
            "{:?} turn={} confirmed={} deck={}/{} hand={} played={} board={} unknown={}",
            snap.mode,
            tr.turn,
            tr.local_hand_confirmed,
            sum,
            snap.my_deck_count,
            snap.my_hand.len(),
            played,
            snap.my_board.len(),
            snap.my_deck_remaining
                .iter()
                .filter(|c| c.card_id.starts_with("DBF_"))
                .count()
        );
        assert_eq!(sum, snap.my_deck_count);
        assert!(snap.my_deck_remaining.iter().all(|c| c.remaining > 0));
        assert!(matches!(snap.mode, GameMode::Constructed | GameMode::ArenaMatch));
    }

    #[test]
    fn resume_large_power_log_and_track_numeric_opening_hand() {
        let dir = std::env::temp_dir().join(format!("bt-power-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let db = CardDb::new(&dir);
        let mut tr = GameTracker::new(vec![]);
        fs::write(dir.join("Arena.log"),"D 10:00:00 DraftManager.OnChoicesAndContents - Draft Deck ID: 1, Hero Card = HERO_08\nD 10:00:00 Draft deck contains card CS2_029\nD 10:00:00 Draft deck contains card CS2_029\nD 10:00:00 SetDraftMode - ACTIVE_DRAFT_DECK\n").unwrap();
        let mut log=String::from("D 10:01:00 GameState.DebugPrintPower() - CREATE_GAME\nD 10:01:00 GameState.DebugPrintGame() - GameType=GT_ARENA\n");
        for payload in [
            "FULL_ENTITY - Creating ID=21 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=1",
            "SHOW_ENTITY - Updating Entity=21 CardID=CS2_029",
            "tag=ZONE value=HAND",
        ] {
            log.push_str(&format!("D 10:01:01 GameState.DebugPrintPower() - {payload}\n"));
        }
        log.push_str(&"D 10:01:03 PowerTaskList.DebugPrintPower() - DUPLICATE\n".repeat(12000));
        fs::write(dir.join("Power.log"), log).unwrap();
        let mut watcher = LogWatcher::new();
        watcher.poll_dir(&dir, &mut tr, &db);
        let snap = tr.snapshot(&db);
        assert_eq!(snap.mode, GameMode::ArenaMatch);
        assert_eq!(snap.my_hand.len(), 1);
        assert_eq!(snap.my_deck_remaining[0].remaining, 1);
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(dir.join("Power.log"))
            .unwrap();
        writeln!(
            file,
            "D 10:01:04 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=21 tag=ZONE value=DECK"
        )
        .unwrap();
        watcher.poll_dir(&dir, &mut tr, &db);
        assert_eq!(tr.snapshot(&db).my_deck_remaining[0].remaining, 2);
        drop(file);
        fs::remove_dir_all(dir).unwrap();
    }
}
