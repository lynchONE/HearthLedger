use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Windows 置顶悬浮窗外观与行为配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayConfig {
    #[serde(default)]
    pub match_options: crate::match_info::Options,
    /// 是否启用悬浮窗
    pub enabled: bool,
    /// 仅允许游戏运行且未最小化时在后台显示。旧版 always_show 默认开启，不迁移。
    #[serde(default = "default_enabled")]
    pub show_in_background: bool,
    #[serde(default = "default_enabled")]
    pub hover_preview: bool,
    #[serde(default = "default_enabled")]
    pub auto_arena: bool,
    #[serde(default = "default_enabled")]
    pub show_mulligan: bool,
    #[serde(default = "default_enabled")]
    pub opponent_badges: bool,
    #[serde(default = "default_enabled")]
    pub opponent_forecast: bool,
    #[serde(default)]
    pub underground_stats: bool,
    /// 是否自动吸附在炉石窗口左右两侧
    pub auto_dock: bool,
    /// 不透明度（0.45 ~ 1.0）
    pub opacity: f32,
    /// 是否开启鼠标穿透（开启后点击直接落到炉石窗口上）
    pub click_through: bool,
    /// 显示左侧悬浮窗（对手/奥秘/战棋对手）
    pub show_left: bool,
    /// 显示右侧悬浮窗（己方剩余牌库/抽牌概率/法力曲线/每日任务）
    pub show_right: bool,
    /// 仅在竞技场选牌时显示卡下选取率，独立于已移除的顶部对局面板。
    #[serde(default = "default_enabled")]
    pub show_draft_scores: bool,
    /// 左侧悬浮窗宽度（逻辑像素 DIP，会随屏幕分辨率与缩放倍率自动放大）
    pub left_width: i32,
    /// 右侧悬浮窗宽度（逻辑像素 DIP）
    pub right_width: i32,
    /// 用户自定义界面缩放倍率（1.0 = 按屏幕分辨率与 DPI 自动适配，范围 0.8 ~ 1.6）
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
}

fn default_enabled() -> bool {
    true
}

fn default_ui_scale() -> f32 {
    1.0
}

/// 竞技场多模态视觉识卡配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmConfig {
    /// 关闭时使用 Windows 离线 OCR。
    pub enabled: bool,
    /// 服务商类型：deepseek / openai / gemini / ollama
    pub provider: String,
    /// API 接口基础地址
    pub base_url: String,
    /// API 密钥（本地 Ollama 可留空）
    pub api_key: String,
    /// OpenAI 兼容网关可单独选择 Responses，不改变已保存密钥绑定的地址。
    #[serde(default)]
    pub use_responses: bool,
    /// 多模态视觉识卡模型（可选，用于竞技场截图辅助识卡）
    pub vision_model: String,
    /// 请求超时时间（秒）
    pub timeout_seconds: u64,
}

/// 每日或每周任务追踪条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestItem {
    pub id: String,
    pub name: String,
    /// 任务类型：play_spells / play_minions / play_battlecry / play_deathrattle /
    /// deal_damage / play_cards / win_games / play_games / arena_games / bg_top4
    pub quest_type: String,
    /// 职业过滤（如 MAGE / WARRIOR，空字符串代表任意职业）
    pub class_filter: String,
    pub current: u32,
    pub target: u32,
    pub reward_xp: u32,
    pub completed: bool,
}

/// 全局持久化配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub hearthstone_install_dir: String,
    pub hearthstone_logs_dir: String,
    pub log_config_path: String,
    pub data_dir: String,
    pub overlay: OverlayConfig,
    pub llm: LlmConfig,
    pub quests: Vec<QuestItem>,
}

impl AppConfig {
    /// 生成默认配置
    pub fn default_with_data_dir(data_dir: impl Into<String>) -> Self {
        Self {
            hearthstone_install_dir: String::new(),
            hearthstone_logs_dir: String::new(),
            log_config_path: String::new(),
            data_dir: data_dir.into(),
            overlay: OverlayConfig {
                match_options: Default::default(),
                enabled: true,
                show_in_background: true,
                hover_preview: true,
                auto_arena: true,
                show_mulligan: true,
                opponent_badges: true,
                opponent_forecast: true,
                underground_stats: false,
                auto_dock: true,
                opacity: 0.94,
                click_through: false,
                show_left: true,
                show_right: true,
                show_draft_scores: true,
                left_width: 310,
                right_width: 310,
                ui_scale: 1.0,
            },
            llm: LlmConfig {
                enabled: false,
                provider: "deepseek".to_string(),
                base_url: "https://api.deepseek.com".to_string(),
                api_key: String::new(),
                use_responses: false,
                vision_model: String::new(),
                timeout_seconds: 25,
            },
            quests: vec![
                QuestItem {
                    id: "q_spells".to_string(),
                    name: "施放 20 个法术".to_string(),
                    quest_type: "play_spells".to_string(),
                    class_filter: String::new(),
                    current: 0,
                    target: 20,
                    reward_xp: 1000,
                    completed: false,
                },
                QuestItem {
                    id: "q_battlecry".to_string(),
                    name: "使用 15 张战吼随从".to_string(),
                    quest_type: "play_battlecry".to_string(),
                    class_filter: String::new(),
                    current: 0,
                    target: 15,
                    reward_xp: 1000,
                    completed: false,
                },
                QuestItem {
                    id: "q_arena".to_string(),
                    name: "完成 3 场竞技场或对战".to_string(),
                    quest_type: "play_games".to_string(),
                    class_filter: String::new(),
                    current: 0,
                    target: 3,
                    reward_xp: 900,
                    completed: false,
                },
            ],
        }
    }

    /// 规范化配置范围，防止非法参数导致界面异常
    pub fn normalize(&mut self, fallback_data_dir: &str) {
        if self.data_dir.trim().is_empty() {
            self.data_dir = fallback_data_dir.to_string();
        }
        self.overlay.opacity = self.overlay.opacity.clamp(0.45, 1.0);
        self.overlay.left_width = self.overlay.left_width.clamp(250, 460);
        self.overlay.right_width = self.overlay.right_width.clamp(250, 460);
        if self.overlay.ui_scale <= 0.1 {
            self.overlay.ui_scale = 1.0;
        }
        self.overlay.ui_scale = self.overlay.ui_scale.clamp(0.8, 1.6);
        if self.llm.timeout_seconds == 0 || self.llm.timeout_seconds > 120 {
            self.llm.timeout_seconds = 25;
        }
        if self.llm.provider.trim().is_empty() {
            self.llm.provider = "deepseek".to_string();
        }
        if self.llm.vision_model.trim().is_empty() {
            self.llm.enabled = false;
        }
    }

    /// 从数据目录加载 config.json，不存在则自动创建默认配置
    pub fn load_or_create(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {}", e))?;
        let cfg_path = Self::config_path(data_dir);
        let data_dir_str = data_dir.to_string_lossy().to_string();

        if cfg_path.exists() {
            let content = fs::read_to_string(&cfg_path)
                .map_err(|e| format!("读取配置文件 {} 失败: {}", cfg_path.display(), e))?;
            let mut cfg: AppConfig =
                serde_json::from_str(&content).map_err(|e| format!("解析配置文件 JSON 格式失败: {}", e))?;
            cfg.normalize(&data_dir_str);
            Ok(cfg)
        } else {
            let cfg = Self::default_with_data_dir(data_dir_str);
            cfg.save()?;
            Ok(cfg)
        }
    }

    /// 将当前配置原子落盘
    pub fn save(&self) -> Result<(), String> {
        let dir = Path::new(&self.data_dir);
        fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
        let path = Self::config_path(dir);
        let json = serde_json::to_string_pretty(self).map_err(|e| format!("序列化配置文件失败: {}", e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &json).map_err(|e| format!("写入临时配置文件失败: {}", e))?;
        if fs::rename(&tmp, &path).is_err() {
            fs::write(&path, &json).map_err(|e| format!("覆盖保存配置文件失败: {}", e))?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("config.json")
    }
}

/// 推算默认数据目录（优先使用可执行文件所在目录下的 data 文件夹，便携无污染）
pub fn resolve_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            // 双击和命令行启动使用同一份配置，兼容旧版从项目根目录启动的缓存。
            let portable = parent.join("data");
            if matches!(
                parent.file_name().and_then(|n| n.to_str()),
                Some("debug" | "release")
            ) && parent
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "target")
                && !portable.join("config.json").exists()
            {
                let project = parent.join("../../data");
                if project.join("config.json").exists() {
                    return project.canonicalize().unwrap_or(project);
                }
            }
            return portable;
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("data")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_turn_settings_are_ignored_and_vision_is_preserved() {
        let mut old = serde_json::to_value(AppConfig::default_with_data_dir("")).unwrap();
        old["llm"]["auto_analyze_turn"] = true.into();
        old["llm"]["turn_coach"] = true.into();
        old["llm"]["enabled"] = true.into();
        old["llm"]["model"] = "text".into();
        old["llm"]["vision_model"] = "vision".into();
        let mut cfg: AppConfig = serde_json::from_value(old).unwrap();
        cfg.normalize("");
        assert!(cfg.llm.enabled);
        assert_eq!(cfg.llm.vision_model, "vision");
        let saved = serde_json::to_value(&cfg.llm).unwrap();
        for key in ["auto_analyze_turn", "turn_coach", "model"] {
            assert!(saved.get(key).is_none());
        }
        cfg.llm.vision_model.clear();
        cfg.normalize("");
        assert!(!cfg.llm.enabled);
    }

    #[test]
    fn test_config_roundtrip() {
        let tmp = std::env::temp_dir().join("hearthledger_cfg_test");
        let _ = fs::remove_dir_all(&tmp);
        let mut cfg = AppConfig::load_or_create(&tmp).expect("应当成功创建默认配置");
        assert_eq!(cfg.quests.len(), 3);
        cfg.overlay.opacity = 0.85;
        cfg.llm.vision_model = "gemini-2.5-flash".to_string();
        cfg.save().expect("保存配置应当成功");

        let reloaded = AppConfig::load_or_create(&tmp).expect("重新加载应当成功");
        assert!((reloaded.overlay.opacity - 0.85).abs() < 0.001);
        assert_eq!(reloaded.llm.vision_model, "gemini-2.5-flash");
        let _ = fs::remove_dir_all(&tmp);
    }
}
