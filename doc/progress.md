# HearthLedger 炉石传说原生 Windows 记牌器 - 开发进展文档

## 2026-12-18 Firestone 深度对齐（第一至四批全部已完成）

- **第一批（已完成并通过验收）**：
  - **位置与折叠持久化 + 最小化拖拽**：`src/config.rs` 新增 `widget_offsets`、`left_folded`、`right_folded`；`src/ui/overlays.rs` 在 `WM_EXITSIZEMOVE` 与分区折叠时发送 `WM_APP_PERSIST_LAYOUT` 自动落盘，并在启动时恢复；最小化圆形徽标（左/右/奥秘助手）支持区分拖动（>5px 进入 `HTCAPTION` 拖拽并独立保存 `*_min` 偏移）与单击还原；新增「重置所有浮窗位置」按钮与托盘菜单项。
  - **战场入场顺序角标**：新增 `OverlayKind::BoardOrder` 与 `render_board_order`（`22×22` 圆形角标，己方冰蓝 `#9fb6d7`、敌方金色 `#ffb948`，按全局亡语结算顺序列 `1/2/3...`，椭圆并集 GDI 裁剪、全程鼠标穿透）。
  - **对手手牌迷你子徽章**：在次圆边缘新增 `13×13` 子徽章（右下衍生礼盒 / 效果抽牌箭头，左下锻造锤 / 同源生成序号 `1..9`），同步扩展 GDI 裁剪区域。
  - **卡行细节与附魔源牌原画**：`Entity` / `DeckCardView` 新增基础费用/身材、被反制（`COUNTERED`）、偷取（`original_owner != controller`）、`art_override`（附加效果 `e\d*` 自动映射源牌，如 `TTN_850e1` → `TTN_850` 海拉）与 `sub_card`；支持手牌 `(+A/+H)` 增益后缀、法力块底部减费绿/涨费红指示条、`30 DIP` 变形缩进子行（含 L 形连接线）、偷取面罩与反制禁止双框徽章，以及标题栏手牌/牌库计数方框悬停提示（`recap:`）。
  - **交互与视觉细节**：法力/徽章数字改用 `Georgia` 衬线字体（中文自动回退微软雅黑）；复制套牌输出完整炉石分享文本（`### 卡组名 / # 职业：... / # 模式：... / 代码`）；导入按钮调用 `DashboardManager::open_tab("deck")` 直达卡组页并聚焦输入框；奥秘助手支持最小化为 `48×48` 深紫圆形 `?` 徽标；新增直播/录屏隐藏（`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`）。
  - **零内存读取三项合规替代**：① 游戏内底部手牌悬停联动高亮（`player_hand_slot_at` 扇形几何映射，不弹冗余预览）；② 好友列表左下角避让（预留 `6.5%` 底部安全边距 + `Ctrl+Shift+F` 临时显隐对手栏）；③ 新增 `src/collection.rs` 本地收藏 JSON 导入（`data/collection.json`，兼容 Firestone/HSReplay/HDT 格式，缺失牌标示 `DimKind::Missing`）。
  - **验收结果**：`node --check` 通过、`cargo test` **89 项全部通过**（0 失败，22 项按需忽略）、`cargo test tracker_images -- --ignored` 零警告通过（新增 `right-feat`、`secrets-min`、`board-order` 等 PNG 并逐张人工核验）。
- **第二批（已完成并通过验收）**：
  - **独立浮窗缩放与不透明度**：`src/config.rs` 新增 `widget_scales`（`0.6 ~ 1.5`）与 `widget_opacities`（`0.4 ~ 1.0`），覆盖 `right`、`left`、`secrets`、`counters`、`timer`、`opp_hand` 6 类浮窗；左右记牌器缩放时保持外侧锚边贴齐；主面板「悬浮窗设置」新增可折叠微调区及「恢复统一缩放与不透明度」按钮。
  - **非标准资源上限角标**：`PlayerMeta` 新增 `MAXRESOURCES` 解析，`GameSnapshot` 暴露 `my_max_mana_cap` / `opp_max_mana_cap` / `my_hero_max_hp` / `opp_hero_max_hp`；新增 `OverlayKind::MaxResources` 与 `render_max_resources`，仅当最大法力 ≠ 10 或最大生命 ≠ 30 时显示可拖拽胶囊角标（圆角矩形并集裁剪）。
  - **局内发现 3 选 1 提示与额外分区/可见性开关**：`src/deck_order.rs` 跟踪全部己方 `ChoiceType=GENERAL` 发现/抉择并在 `DebugPrintEntitiesChosen` / `SendChoices` 时清空；右侧记牌器新增 `发现候选` 区（槽位 7），`Badges` 浮窗在发现进行时于候选卡下方显示 `牌库 ×N · 手牌 ×M · 已出 ×K`；`其他` 区支持 `show_generated_separate_zone` 按 `原牌` / `衍生 / 生成` 分段；新增 `hide_opp_in_mulligan`（未指定对手卡组时默认换牌隐藏左栏）与 `close_on_game_end`（关闭时保留终局快照直至新局或退出游戏）。
  - **本地战绩历史与标题栏胜率条**：新增 `src/history.rs`（`data/matches.json`，最多保留 5000 场），在 `record_match_finished` 自动写入，在 `recompute_snapshot_and_advice` 落盘并统计 `deck_wr` 与 `matchup_wr`；右侧记牌器标题栏下方新增 `24 DIP` 双格胜率概览条（`总计 XX% W-L | 对职业 XX% W-L`）。
  - **悬停卡面精修与酒馆战棋换肤**：纯单卡悬停预览改为 `12 DIP` 圆角无内框柔和冰蓝外发光并配合 `CreateRoundRectRgn` 裁剪；酒馆战棋左右浮窗替换为 Firestone 深靛蓝/冰蓝扁平风格（含星级/铸币/血甲三格汇总与 `26 DIP` 商店/阵容卡条）。
  - **最终验收结果**：`node --check` 通过、`cargo test` **91 项常规测试全部通过**（0 失败，22 项按需忽略）、`cargo test tracker_images -- --ignored` 零警告通过（共 29 张 Direct2D 渲染图，含 `discover`、`max-resources`、`bg-left`、`bg-right` 并逐张人工核验）、`cargo run -- --self-test` 全模式自检通过、`cargo build --release` 成功产出单文件 `target\release\hearthledger.exe`（**5.67 MiB**，仅余 3 条原有测试辅助方法 `dead_code` 提示，零错误）。完整总结已更新至 `README.md`（未新建额外总结文件）。
- **第三批（已完成）**：
  - **Firestone 细分开关与锁窗**：`src/match_info.rs` 与 `src/config.rs` 对照 `preferences.ts` 新增 14 项细粒度开关（`show_weapon_board_order`、`sort_hand_by_zone_order`、`opp_sort_hand_by_zone_order`、`show_unknown_cards`、`show_opp_turn_draw`、`show_opp_buff_in_hand`、`show_opp_seq_info`、`highlight_related_cards`、`secrets_go_to_bottom`、`use_enchantment_name`、`show_opp_attack_counter`、`opp_group_by_zone`、`opp_darken_used_cards`、`group_same_cards_together`、`disabled_counters`）以及 `lock_widgets`（禁止拖拽标题栏与最小化圆标）、`show_quests_widget`、`show_arena_session_widget`、`board_order` 独立缩放与不透明度。
  - **独立任务与竞技场轮次浮窗**：新增 `OverlayKind::Quests`（最多 4 条未完成任务进度条，默认关闭）与 `OverlayKind::ArenaSession`（当前竞技场轮次胜负 + 最近 6 场对手职业红绿圆点，自动逆序推算至 12 胜或 3 负边界），均支持持久化拖拽偏移与锁定。
  - **扩展机制独立圆形计数器**：`src/counters/progress.rs` 新增连击牌、他职业牌（联动 `power.rs` 英雄职业）、地标使用次数、己方回合掉血、无界空宇计数（`GDB_142`）；`stats.rs` 将元素连击（13）、连击牌（14）、他职业牌（15）、无界空宇（16）、回合自残（17）、地标使用（18）、消耗尸体（19）提升为独立圆形卡图徽章，上限增至 10 并支持按槽位隐藏。
- **第四批（已完成并通过最终验收）**：
  - **战绩统计工作台**：`src/history.rs` 新增 `arena_session_summary`、`delete_by_timestamp`、`stats_json`；`local_api.rs` 新增 `GET /api/history` 与 `delete_history_item`；`dashboard.html` 新增第 6 栏 `▤ 战绩统计`（模式/套牌筛选、4 项 KPI、套牌胜率排行与一键加载/复制、11 职业对阵胜率网格、最近 50 场明细与 CSV 复制导出）。
  - **捕获卡组目录与发现选取率联动**：「卡组与任务」页展示 `Decks.log` 自动捕获的 `known_decks`（一键加载/设为对手/复制）；竞技场实战中 `current_choices` 自动联动 `pick_stats` 在发现卡片下方追加 `选取 XX.X%`。
  - **双主题切换、脱敏配置导入导出与 0 警告**：`dashboard.html` 新增「炉石暗金 / Firestone 深蓝冰蓝」切换；新增 `reset_firestone_defaults`（保留密钥与任务）、`export_config`（强制清空 `api_key`）、`import_config`；为原有 3 条测试辅助方法（`Impact::matches`、`GameSnapshot::clock_text`、`OpponentHandCard::age`）补全 `#[cfg(test)]`。
  - **最终验收结果**：`node --check` 通过、`cargo test` **91 项通过，0 失败**（22 项按需忽略）、`cargo test tracker_images -- --ignored` 零警告通过（共 32 张 Direct2D 渲染图，含 `quests-widget`、`arena-session`、`counters-ext`、`discover` 并已核验，顺手放宽任务浮窗名称截断至 13）、`cargo run -- --self-test` 通过、`cargo build --release` 成功产出 `target\release\hearthledger.exe`（**5.82 MiB**，**0 错误、0 警告**）。

## 2026-12-18 对照 Firestone 1:1 重构记牌器（已完成）

- **阶段 1（已完成）**：对照 Firestone 开源版本 `0a30f06`（`decktracker-theme.scss` 与各 overlay 组件）及本机渲染截图完成全量差异核对，确认采用「纯原生 Direct2D + 全套独立悬浮组件 + 默认严格纯净 Firestone（增强项保留于设置可选）」方案。
- **阶段 2（已完成）**：扩展 `src/match_info.rs` 对齐 Firestone 默认配置（默认宽度 `227 DIP`、按稀有度着色的法力块、按区域分组、已用区变暗、独立奥秘助手/计数器/回合计时器；默认关闭单抽概率列、内置法力条、独立战场区与对手预测，均保留可选开关）；新增双方累计/当前回合计时状态；在 `src/carddb/tiles.rs` 过滤官方洋红占位图并预生成 `16×4` 模糊暗化延展条；在 `src/ui/tracker.rs` 新增最小化圆标、奥秘助手、回合计时器与圆形计数器默认布局；`Cargo.toml` 启用剪贴板特性用于一键复制卡组代码；`cargo check --tests` 编译通过。
- **阶段 3–5（已完成）**：
  - 新增 `src/ui/render/theme.rs`：精确复刻 Firestone `0a30f06` `decktracker-theme.scss` 色板（`#07081f` / `#101530` / `#1f2142` / `#303352` / `#5a5f87` / `#9fb6d7` / `#ffe3ba` / `#ffb948`）、26 DIP 固定行高记牌条（稀有度整块法力块、左侧模糊延展底图 + 右侧渐隐卡图、8 向 `1px` `#181818` 描边卡名、`23×23` 冰蓝双层边框状态徽章、暖金/青色关联高亮、已用/排除变暗蒙层）与矢量图标。
  - 重构 `src/ui/render/decks.rs`、`table.rs`、`stats.rs`：实现左右同构 `30 DIP` 控制栏（字标 + 设置/最小化/关闭）、`30 DIP` 标题栏（套牌名 + 一键复制/导入 + 双 `60×30` 手牌/牌库计数方框）、死亡骑士符文栏、Firestone 区域结构（当前效果 / 牌库中[含牌库顶/牌库中/牌库底左对齐子标题] / 手牌中 / 可选战场 / 其他 / 可选墓地）与统一平滑滚动容器（支持 `group_by_zone` 合并模式）。
  - 新增 `src/ui/render/widgets.rs` 并扩展 `src/ui/overlays.rs`、`src/ui/mod.rs`、`src/ui/tray.rs`：禁用 Win11 默认圆角与灰边，实现最小化 `56×56` 圆形悬浮徽标、独立奥秘助手浮窗（职业彩边 + 已排除沉底变暗 + 滚动 + 关闭）、独立回合计时器浮窗（当前回合/总时长/双方用时/75 秒烧绳条）、独立圆形计数器与场攻徽章（椭圆+胶囊 GDI 裁剪、空隙透明穿透）、顶部双圆叠加对手手牌标记、冰蓝微光卡面预览与拖动偏移记忆。
  - 同步更新 `src/ui/dashboard.html` 与 `src/ui/local_api.rs` 设置项（宽 200~440 DIP，默认 227 DIP，含全部 Firestone 开关及可选增强开关）。
- **阶段 6（已完成）**：
  - 通过 22 张 Direct2D 渲染图（`tracker_images`）逐张视觉验收并完成二轮细节打磨：使用 `ID2D1Layer` + 线性渐变透明度蒙版实现卡图与左侧模糊延展底图无缝融合（并将 18% 暗化蒙层一并放入蒙版层内消除明暗跳变）、标题栏改为单像素分割线、实现中英文混排加权截断、微调对手手牌次圆偏移避免文字被遮挡、无费用附加效果隐藏问号。
  - 验收结果：`node --check` 语法通过、`cargo test` **88 项常规测试全部通过**（22 项按需忽略）、`cargo test tracker_images -- --ignored` 通过、`cargo run -- --self-test` 全模式自检通过、`cargo build --release` 成功产出单文件 `target\release\hearthledger.exe`（**5.44 MiB**，非测试构建仅余 3 条原有 `#[cfg(test)]` 辅助方法的 `dead_code` 提示，零错误）。已将完整总结更新至 `README.md`（未新建额外总结文件）。

## 2026-12-16 移除回合教练

- 移除对局打法分析、自动请求、追问窗口和对应快捷键。旧配置中的回合分析开关不再生效。
- 保留实战记牌、竞技场选取率和起手标记。视觉模型仅用于手动识别竞技场候选卡。

## 2026-12-16 选牌识别和独立评分条

- 从同一帧提取卡名笔画并校正卷轴弧度，用卡牌说明中顺序一致的片段辅助匹配。支持普通选牌和传说团队提示。
- 三个独立评分条按左、中、右原位置显示。未确认的牌保留占位，其他牌照常显示单卡分，全部确认后标星。悬停评分条可看评分依据。
- 回放原始截图的三种窗口偏移，验证三张卡牌的 ID、顺序和推荐数。通过本机猎人选牌界面验证传说团队的三张主牌，以及右侧 0/30 的计数。

## 2026-12-16 对局分区记牌

- 右侧悬浮窗和主面板同步显示剩余卡牌、手牌、已打出。卡牌按各自的区域排序，三段都支持在悬浮窗中查看中文卡面。牌局结束后自动隐藏。
- 构筑用本次排队的套牌代码，竞技场沿用本轮选牌和对应开局代码。按己方从手牌打出的动作累计次数，回手再打另计，排除弃牌、技能和对手出牌。
- 在本机回放竞技场、天梯起手和中后期日志，校验牌库总数与逐张统计。国服官网缩略图和大图按实际 JPEG 或 PNG 内容解码。

## 项目定位与合规边界
- **技术栈**：纯 **Rust + 微软官方原生 Win32 / Direct2D / DirectWrite / WinRT OCR (`windows-rs`)**，零 Electron / 零 WebView2 浏览器内核、零 GC、低内存（目标常驻 ~10–25MB，静默 CPU ~0%）。
- **合规原则**：严格仅读取炉石客户端官方 `log.config` 输出的本地明文日志与合规被动截屏（仅限竞技场 3 选 1 辅助识卡），绝不读取游戏内存、绝不注入进程、绝不模拟任何键鼠操作。
- **支持模式**：传统对战（标准/狂野/休闲/乱斗）、**竞技场（选牌 3 选 1 评分 + 实战记牌与战术参谋）**、酒馆战棋（升本节奏、流派分析、三连提醒、对手上次阵容快照）。

---

## 阶段进展记录

### 阶段 1：初始化 Rust 原生工程与中文卡牌库模块（已完成）
- 已选型并搭建 `Cargo.toml`（适配本机 Rust 1.87 + MSVC，启用 `windows-rs` 0.58、轻量同步 `ureq`、`png`、`serde`、`regex`、`base64`、`chrono`）。
- 已完成 `src/config.rs`：实现 `data/config.json` 原子持久化，涵盖悬浮窗参数、大模型配置与每日/每周任务。
- 已完成 `src/carddb/`：内置离线中文核心卡库 + 本地缓存 + 炉石客户端及国服官网卡库一键同步 + OCR 容错中文模糊搜卡。
- 已完成 `src/parser/deckstring.rs`：官方 Base64 + Varint 卡组代码编解码与多行文本提取。
- 验收结果：`cargo test` 全部 3 项单元测试通过（耗时 0.01s）。

### 阶段 2：实现日志监听与多模式状态机解析（已完成）
- 已完成 `src/gamestate.rs`：构建全模式对局快照模型（传统对战、竞技场选牌/实战、酒馆战棋、奥秘自动排除、对手手牌追踪、战棋对手上次阵容快照、每日任务进度自动累加）。
- 已完成 `src/parser/power.rs`：精准解析 `GameState.DebugPrintPower()` 与 `DebugPrintGame()`（自动屏蔽 `PowerTaskList` 防止重复事件），支持自动锁定本地玩家与实时状态更新。
- 已完成 `src/parser/arena.rs`：实现 `Arena.log`、`LoadingScreen.log`、`Decks.log` 解析，自动感知选牌、场景切换与卡组代码。
- 已完成 `src/logwatch.rs`：实现 `log.config` 一键安全备份与写入、兼容国服/外服路径的跨会话日志增量监听，以及内置三大模式仿真演示器。
- 验收结果：`cargo test` 全部 4 项单元测试通过。

### 阶段 3：构建三模式 AI 辅助决策引擎（已完成）
- 已完成 `src/ai/constructed.rs`：实现精确过墙斩杀搜索（含嘲讽、圣盾、法伤加成、幸运币、直伤法术、冲锋与英雄技能 0/1 背包求解）、起手留牌评分、优势白吃与满费出牌节奏规划、奥秘警示。
- 已完成 `src/ai/arena.rs`：实现竞技场 3 选 1 评分引擎（单卡强度 + 分阶段曲线补强/高费防卡手惩罚 + 解场/AOE/过牌/嘲讽/种族协同动态修正 + 档次标签与中文理由）。
- 已完成 `src/ai/battlegrounds.rs`：实现酒馆战棋三连机会实时检测、主力流派识别、核心随从提示、升本节奏参考与对手上次碰面阵容战力对比。
- 已完成 `src/ai/llm.rs`：实现统一大模型参谋客户端（支持 DeepSeek / Gemini / OpenAI 兼容 / 本地 Ollama 纯文本战术分析与多模态视觉识卡）。
- 验收结果：`cargo test` 全部 6 项单元测试通过（含精确过墙斩杀与竞技场动态评分校验）。

### 阶段 4：实现竞技场合规截屏与 WinRT 离线 OCR（已完成）
- 已完成 `src/ocr.rs`：实现仅被动抓取炉石竞技场 3 选 1 候选区域的 GDI 内存截图，进程内直接调用 Windows 10/11 原生 `Windows.Media.Ocr`（优先简体中文语言包）离线识卡并匹配中文卡牌库，同时支持可选多模态视觉大模型识图。
- 已完成 `src/ui/tracker.rs`：实现 Win32 `FindWindowW` + `DwmGetWindowAttribute` 精准追踪《炉石传说》窗口（兼容国服中文标题与外服英文标题），自动计算左右双窗与顶部 AI 参谋条的吸附坐标。
- 验收结果：`cargo test` 全部 6 项测试通过。

### 阶段 5：实现 Direct2D 置顶吸附悬浮窗与系统托盘（已完成）
- 已完成 `src/ui/render.rs`：纯 Direct2D + DirectWrite 微软雅黑硬件绘制引擎，实现炉石酒馆暗黑烫金风格记牌条（费用蓝晶、稀有度边条、实时抽牌概率、已抽完变灰）、8 柱法力曲线图、对手手牌回合标记、奥秘警示框、每日任务进度条、战棋对手阵容卡片以及竞技场 3 选 1 三栏并排大评分卡视图。
- 已完成 `src/ui/overlays.rs`：三块独立 Win32 无边框置顶半透明悬浮窗（不抢游戏焦点、Win11 原生圆角、支持非穿透时拖动标题栏微调、动态切换 `WS_EX_TRANSPARENT` 鼠标穿透、事件驱动重绘实现静默 0% CPU）。
- 已完成 `src/ui/tray.rs`：Windows 系统托盘图标、中文右键快捷菜单与 5 组全局快捷键（`Ctrl+Shift+H/T/A/S/D`）。
- 验收结果：`cargo check --tests` 零错误通过。

### 阶段 6：实现原生 Windows 中文主控设置面板与完整主循环（已完成）
- 已完成 `src/ui/dashboard.rs`：纯 Win32 原生中文主控设置面板（支持高 DPI 按比例自适应缩放），涵盖一键日志配置、卡牌库同步、三大模式演示切换、竞技场 3 选 1 工作台（职业选择、OCR 识卡、3 栏模糊搜卡实时打分、一键选定入套牌）、卡组代码导入、每日任务增删与重置、悬浮窗外观与大模型 API 配置以及实时状态日志框。
- 已完成 `src/ui/mod.rs` 与 `src/main.rs`：打通 `PerMonitorV2` DPI 感知、后台 150ms 日志监听与炉石窗口追踪、轮到我方回合可选自动大模型触发、`--self-test` / `--setup-log` 命令行工具以及 Release 无控制台黑框原生 `.exe` 入口。

### 阶段 7：全量编译测试与文档总结（已完成）
- 扩充了酒馆战棋三连检测、敌方奥秘自动排除与每日任务实时计数单元测试，共 **8 项单元测试全部通过（0.01s）**，全工程 **0 错误、0 警告**。
- 完成 `--self-test` 三模式端到端自检：验证竞技场实战精确过墙斩杀、竞技场第 14 抓动态曲线加权评分与酒馆战棋三连/流派/对手对比输出。
- 完成 `cargo build --release` 优化编译并实测真实 Windows 运行指标：
  - 单文件 `.exe` 体积：**3.80 MB**（`target\release\hearthledger.exe`）
  - 启动存活验证通过（3 块 Direct2D 置顶悬浮窗 + 原生主控面板 + 托盘正常运行），工作集内存约 **52.00 MB**，启动及首帧绘制累计 CPU 仅 **0.234 秒**。
- 已在项目根目录编写完整中文总结文档 `README.md`（未额外新建冗余总结文件）。

### 阶段 8：高分屏自适应与视觉全面重构（已完成）
- **根因定位**：实机定位到 4K（`3840×2160`，175% DPI）屏幕下原有 Direct2D 写死 96 DPI 与固定 276 物理像素导致字体过小，同时基础 Win32 控件视觉过于简陋。
- **Direct2D 悬浮窗重绘与高分屏自适应 (`src/ui/tracker.rs`, `src/ui/render.rs`, `src/ui/overlays.rs`)**：
  - 实现按屏幕分辨率与系统 DPI 双维度自动计算缩放倍率（4K 175% 屏幕自动放大至 `181%`），并结合用户自定义 `ui_scale`（`80% ~ 160%`）通过 Direct2D `SetDpi` 原生高清矢量缩放。
  - 引入 Direct2D 线性渐变画刷、炉石暗黑烫金顶栏与边框、发光蓝晶费用徽章、稀有度色条、状态胶囊徽标、32 DIP 大号记牌条、5 步完整斩杀路径展示以及三栏竞技场豪华评分卡。
- **现代暗黑炉石风按需主控面板 (`src/ui/local_api.rs`, `src/ui/dashboard.rs`, `src/ui/dashboard.html`)**：
  - 使用原生 Win11 深色标题栏 + `webview2-com 0.34` 按需承载内嵌现代暗黑炉石风前端；关闭窗口时彻底销毁 WebView2 Controller 与 HWND，保障打游戏期间零浏览器内核内存残留。
  - 新增竞技场 3 选 1 实时中文模糊搜索联想选卡、实时可视化法力曲线、高分屏缩放/宽度/透明度滑块即时生效与大模型服务商一键预设。
- **实机 4K 截图与性能验收**：实机截图确认悬浮窗字迹大而锐利、主控面板美观无截断；单文件 Release 仅 `3.95 MB`，主进程工作集内存约 `62.77 MB`，全部 8 项单元测试通过且零警告。
