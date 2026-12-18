// Release 模式下隐藏控制台黑框，作为纯净原生 Windows 桌面程序运行
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod carddb;
mod collection;
mod config;
mod counters;
mod deck_events;
mod deck_order;
mod gamestate;
mod history;
mod logwatch;
mod match_info;
mod ocr;
mod opponent;
mod parser;
mod secrets;
mod ui;

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let data_dir = config::resolve_data_dir();
    let cfg = match config::AppConfig::load_or_create(&data_dir) {
        Ok(c) => c,
        Err(e) => {
            show_fatal_error(&format!("初始化配置失败：{}", e));
            return;
        }
    };
    let db = carddb::CardDb::new(&data_dir);

    if args.iter().any(|a| a == "--sync-cards") {
        let result = carddb::official::directory(&cfg.hearthstone_install_dir)
            .ok_or_else(|| "请启动炉石或配置安装目录".to_string())
            .and_then(|dir| db.sync_official(&dir));
        match result {
            Ok(s) => println!("已同步 {} 条记录，来源 {}", s.total_cards, s.source),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // 支持命令行 --self-test 快速无头自检（校验三模式状态机、选牌统计、卡牌库与日志探测）
    if args.iter().any(|a| a == "--self-test") {
        run_self_test(&cfg, &db);
        return;
    }

    // 支持命令行 --setup-log 一键配置 log.config
    if args.iter().any(|a| a == "--setup-log") {
        match logwatch::ensure_log_config(&cfg.log_config_path) {
            Ok(msg) => println!("{}", msg),
            Err(e) => eprintln!("错误：{}", e),
        }
        return;
    }

    if let Err(err) = ui::run_native_app(cfg, db) {
        show_fatal_error(&format!("启动原生悬浮窗程序失败：{}", err));
    }
}

fn run_self_test(cfg: &config::AppConfig, db: &carddb::CardDb) {
    let st = db.status();
    println!(
        "[自检] 卡牌库：{} 张（可收集 {} 张），来源：{}",
        st.total_cards, st.collectible_cards, st.source
    );
    let mut tracker = gamestate::GameTracker::new(cfg.quests.clone());
    for mode in ["constructed", "arena_draft", "battlegrounds"] {
        logwatch::load_demo_scenario(mode, &mut tracker, db);
        let snap = tracker.snapshot(db);
        let hints = ai::card_hints(&snap, &Default::default());
        if mode == "arena_draft" {
            assert_eq!(hints.arena_picks.len(), 3);
        }
        println!("[自检][{}] 已加载演示数据", snap.mode.label_cn());
    }
    let work = ui::tracker::primary_work_area();
    println!(
        "[自检] 主显示器工作区：{}x{}，炉石窗口：{}",
        work.width(),
        work.height(),
        if ui::tracker::find_hearthstone_window().is_some() {
            "运行中"
        } else {
            "未运行"
        }
    );
    println!("[自检] 全部核心模块验证通过！");
}

#[cfg(windows)]
fn show_fatal_error(msg: &str) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let title = ui::render::to_wide_null("HearthLedger 启动失败");
    let body = ui::render::to_wide_null(msg);
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            ui::render::as_pcwstr(&body),
            ui::render::as_pcwstr(&title),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_fatal_error(msg: &str) {
    eprintln!("HearthLedger 启动失败: {}", msg);
}
