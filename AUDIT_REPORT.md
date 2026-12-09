# Rummo 本地安全与性能审计

## 范围

审计从 Windows 主工作树 `D:\rummo` 的已提交版本 `c3fd841` 开始，在 `D:\rummo-ai-security-audit` 的 `ai-security-audit` 分支操作。主工作树停在 `main`，其 `Cargo.toml` 未提交修改仍在。审计分支未推送或合并。

根 Cargo 工程包含 `rummo` 插件和默认成员 `tools/run-server`。`.cargo/config.toml` 指定 `cargo build-plugin` 构建 `wasm32-wasip2` 组件。`rust-toolchain.toml` 固定 Rust 1.100.0。`.github/workflows/wiki.yml` 只部署 Wiki。本次覆盖本仓库 `src`（55 个跟踪文件）、插件的依赖锁文件、匹配版本的 Pumpkin WIT 接口和相关包装类型，以及启动器的构建入口。未运行 Pumpkin 或进行游戏内验证。

| 模块 | 检查内容 |
| --- | --- |
| `lib`、`config`、`i18n`、`commands` | 注册与卸载顺序、文件解析、权限和数值参数、locale 和占位符 |
| `events` | BlockBreak、掉落、战斗与摔落、空手和方块交互、锻造点击及关闭、玩家加入和离开。检查取消事件、可选资源、槽位和输入数值 |
| `abilities` | 持续时间和冷却运算，激活、到期、离线回收，调度跨 host 调用及锁范围 |
| `skills` | XP 算术、等级上下限、采矿掉落、斧和剑、徒手、杂技、锻造物品组件和库存状态 |
| `storage` | 键格式、待写缓存、事务写入、失败重试、重入防护、卸载保存 |
| `ui` | Bossbar 锁、索引不变量、更新合并、刷新和隐藏调度 |
| `tools/run-server` | 构建目标、可执行文件选择、参数传递和路径边界 |

插件源码无手写 `unsafe` 或 `extern`，组件导出在 `src/lib.rs:91` 由 API 宏生成。ABI 内存、尺寸和对齐依赖 WIT 绑定。本次核对了相关资源类型和编译目标，未逐条证明生成绑定或 Pumpkin 宿主实现的正确性。未发现源码中的 `.await`，已按 host 调用可能让出的规则核对锁。生产代码的 `expect` 用于互斥锁。Bossbar 的两处直接索引使用了同一把锁保护的地图，由更新入口与移除入口共同维持索引前置条件。

## 高危

在本次仓库源码审查与支持的构建验证范围内，未确认高危项。上游不安全代码告警的可达性结论见下文。

## 中危及处置

| 位置 | 影响、处置 | 状态 |
| --- | --- | --- |
| `Cargo.lock:314` | `serde_json 1.0.154` 命中 RUSTSEC-2026-0649、0650、0659。依赖树包含 WIT 构建工具和 Pumpkin API 的运行时路径，后者包含解析物品组件 JSON 的调用。Cargo 已将锁定版本更新为 `1.0.157`。 | 已修复 `17b2b05` |
| `src/abilities/ability_registry.rs:32`、`src/abilities/active_ability_manager.rs:34` | 零时长会跳过到期调度，但仍可能应用属性修饰。配置载入现在拒绝零有效时长，并扩展了配置校验测试。 | 已修复 `f657bf4` |
| `src/abilities/ability_lifecycle_service.rs:111`、`src/events/player_join_event.rs:41` | 玩家离线时到期回调无法清理属性。加入时对 Super Breaker 应用已有 Berserk 的恢复策略，仅在没有活动实例时清理。 | 已修复 `a0c2e56`，宿主实际属性恢复仍待验证 |
| `src/abilities/cooldown_manager.rs:18`、`src/lib.rs:77` | 冷却表保留所有曾触发技能的玩家状态。每 1200 tick 清理过期技能和空玩家条目，保留未过期条目与离线期间的有效冷却。 | 已修复 `a964f36` |
| `src/skills/forging/window.rs:354` | 背包满时，关闭流程取出锻造保留槽中的物品，随后只能记录警告，物品可能丢失。固定版本的接口只提供逐槽读写，未找到支持原样投放物品堆的接口。需要宿主交付接口或跨关闭及重登保留的返还机制。 | 开放 |
| `src/skills/forging/window.rs:210`、`src/skills/forging/window.rs:285`、`src/events/forging_inventory_event.rs:98` | 输入消费、输出写入和关闭返还是多个 host 调用。固定 WIT 的点击及关闭事件仅有界面类型，缺少窗口实例标识。需要验证宿主回调顺序及库存事务契约，才能修复可能的旧会话修改或部分完成。 | 开放，静态识别的状态一致性风险 |
| `src/abilities/active_ability_manager.rs:93`、`src/abilities/ability_lifecycle_service.rs:97` | 活跃效果按时间排队，重复激活和旧到期回调缺少同一玩家同一技能的代际核对。短冷却配置或延迟回调下，旧回调可能提前清除新效果。需要在施加与移除 host 调用之间协调实例所有权，并验证宿主顺序。 | 开放 |

## 建议

- `Cargo.lock:96` 的 `heapless 0.7.17` 经 `tracing-serde-structured 0.4.0` 引入。上游报告 RUSTSEC-2026-0574 至 0582 共九项 unsound 告警，修复版本为 `>=0.9.4`。本地源码确认 tracing 使用 `heapless::Vec` 和 `FnvIndexMap`，没有验证公告涉及的方法或条件在 Rummo 入口可达。依赖上游兼容升级。
- `Cargo.lock:12` 的 `atomic-polyfill 1.0.3` 存在 RUSTSEC-2023-0089（不维护），扫描没有给出修复版本。`Cargo.lock:179` 的 `pin-project-lite 0.2.18` 被撤回。
- `src/config.rs:11`、`src/i18n.rs:137`、`src/storage/sqlite.rs:35` 会读取完整配置、语言文件或数据库行。它们由服务器管理员或本地持久化控制。若部署环境需要文件配额，应先确定大小、语言文件数量和数据保留策略。
- `src/ui/bossbar_scheduler.rs:19` 使用 `try_lock` 串行处理可能让出的刷新回调。其他代码不等待这把锁。未来维护时需保留此不阻塞条件。
- `src/events/mining_event.rs:60` 保留了基线已有的 Clippy `needless_return` 警告。

## 性能

| 路径 | 代码证据 | 提交 |
| --- | --- | --- |
| 玩家近战 `src/events/attact_event.rs:41` | 复用第一次防御者查找。通过职业流的单次攻击不再为护甲、缴械或流血重复遍历玩家列表和读取实体 ID。 | `1d22783` |
| 自动保存 `src/storage/cache.rs:38` | 将待写 HashMap 移交给写入批次，保存开始时少一次整表复制。失败重试合并旧批次并优先保留更新值。 | `10c529a` |
| BlockBreak 等 XP 路径 `src/skills/skill_manager.rs:200` | 一次缓存锁内返回变更前后进度，每次经验更新省去一次加锁和一次查找。 | `eba1861` |

BlockBreak 已借用区块标识符查表。活动队列用堆提取已到期条目，Berserk 的成员检查仍线性扫描堆。Bossbar 每 4 tick 处理合并后的 dirty 条目和过期状态。redb 批次写入时仍会打开数据库。这些路径未做结构调整。以上差异来自静态代码对比与常规构建和测试，未测量 TPS、延迟或内存用量。

## 验证

| 检查 | 结果 |
| --- | --- |
| `cargo clippy --all-targets` | 基线通过，默认只覆盖启动器。最终以 `--locked` 重跑通过。 |
| `cargo clippy --locked -p rummo --all-targets --target wasm32-wasip2` | 基线与最终通过，插件一项既有 `needless_return`，测试目标重复报告一次。 |
| `cargo check --locked -p rummo --all-targets --target wasm32-wasip2` | 七项改动均在提交前通过。 |
| `cargo test --locked -p rummo` | 七项改动均在提交前通过。前三项各 57 个，加入冷却清理测试后各 58 个。 |
| `cargo fmt --all -- --check` | 通过。 |
| `cargo build-plugin --locked` | 通过，生成 `target/wasm32-wasip2/debug/rummo.wasm`（44,459,264 字节）。 |
| `cargo audit` | 基线扫描 67 项依赖，3 项漏洞及 11 项警告，退出码 1。 复扫 67 项依赖，0 项漏洞及 11 项警告，退出码 0。 |
| `git diff --check` | 每次源码提交前和最终范围均通过。 |
| Pumpkin 游戏内验证及压测 | 未运行。上线前需用维护者的本地 Pumpkin 实例确认重登清理、相邻激活与到期顺序和锻造关闭时的库存交付。 |
