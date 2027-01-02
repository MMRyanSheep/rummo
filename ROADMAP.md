# Pumpkin Plugin API 升级路线图

目标：把 rummo 从 WIT `pumpkin:plugin@0.2.0` 迁移到上游正在开发的 WIT `0.3.0`，并借新接口删掉现有的绕过方案。

上游调研截止 2027-01-01，基于 `master` @ `1a9dc6e1` 和 `feat/v0.3-plugin-api` @ `94b2883d`。0.3 仍在开发，开工前请重新核对标有「上游」的条目。

## 现状

**crate 版本和 WIT 版本是两套编号，不要混淆。**

| | SDK crate | WIT | 状态 |
| --- | --- | --- | --- |
| rummo 当前 | `0.3.0+26.4-26.70` | `0.2.0` | crates.io 最新版 |
| 上游 `master` | `0.3.1+26.4.1-26.70` | `0.2.1` | 已打 tag，crates.io 尚未发布 |
| 上游 `feat/v0.3-plugin-api` | 仍标 `0.3.1` | `0.3.0` | 开发中，未合入 `master` |

### 试编译结果

用 rummo `e408ef7` 的副本，不改源码，分别接上游两个版本：

| 目标 | `cargo check`（wasm32-wasip3，含测试代码） | `cargo test -p rummo` |
| --- | --- | --- |
| `master`（WIT 0.2.1） | 通过 | 307 通过，25 忽略 |
| `feat/v0.3-plugin-api`（WIT 0.3.0） | 通过 | 307 通过，25 忽略 |

没有运行 `cargo build-plugin`，也没有在服务器里加载过。**编译通过不代表行为正确**，见下面第 2 条。

### 关键结论

1. **0.3 必须与服务器同步切换。** 现有服务器只接受 `0.2.x` 插件，0.3 分支的服务器目前只接受 `0.3.x`。分支里已有 0.2 适配代码，但注明尚未启用。
2. **熔炼的「Understanding the Art」在 0.3 上会出错，且编译器不报错。** rummo 依赖 `FurnaceExtractEvent` 先于 `PlayerExpChangeEvent` 触发。0.3 改为取出物品、发放经验之后才触发，于是本次加成丢失，残留标记还可能误加到玩家下一次获得的经验上。
3. **事件优先级在 0.3 才真正生效。** 现在按注册顺序执行；0.3 中阻塞处理器按 `Lowest` → `Highest` 执行，同级按注册顺序，非阻塞处理器最后并发执行。
4. **方块掉落类功能要等 0.3。** 修复 `BlockDropItemEvent` 的 [Pumpkin-MC/Pumpkin#5433](https://github.com/Pumpkin-MC/Pumpkin/pull/5433) 以 0.3 分支为目标，并让 0.2 插件保持「只能取消」的旧行为。
5. **0.3 删除的接口只有旧的区块生成器 API**，rummo 没有使用。

## 阶段总览

| 阶段 | 内容 | 前置条件 | 规模 |
| --- | --- | --- | --- |
| 0 | 护栏与基线 | 无，可立即开始 | 小 |
| 1 | 升级到 SDK 0.3.1（WIT 0.2.1） | crates.io 发布 0.3.1 | 小 |
| 2 | 切换到 WIT 0.3.0，行为对齐 | 可先在分支开发；合入 `main` 要等上游发版 | 中 |
| 3 | 重构锻造与分解窗口 | 阶段 2 | 大 |
| 4 | 启用方块掉落功能 | 阶段 2 + #5433 合入 | 中 |
| 5 | 命令与背包操作收尾 | 阶段 2 | 小 |
| 6 | 区域 tick、批量方块读写 | 上游接口定稿 | 待定 |

阶段 3、4、5 互不依赖。建议先做 4，它能让最多已写好的功能生效。

## 阶段 0：护栏与基线

- [x] `Cargo.toml` 改为精确版本 `=0.3.0`。`"0.3.0"` 允许升到任意 `0.3.x`，若上游以 `0.3.x` 发布 WIT 0.3.0，一次 `cargo update` 就会产出旧服务器拒绝加载的插件。
- [x] 增加不阻塞合并的定时 CI（`.github/workflows/upstream-compat.yml`），每天对上游 `master` 和 0.3 分支执行检查、测试和构建。定时任务要等该文件进入 `main` 后才会运行。
- [x] 删除 `.coderabbit.yaml` 中对 `docs/pumpkin-api.md` 的引用，该文件已在 `a5863b9` 中移除。
- [ ] 在当前版本按下方清单记录一份游戏内基线（由维护者执行）。

**完成标准**：依赖不会意外升级；上游破坏性改动能被 CI 发现；基线清单已填写。

### 游戏内基线清单

升级前填写「当前结果」，阶段 1 至 3 完成后逐项对照。

| 场景 | 操作 | 当前结果 |
| --- | --- | --- |
| 熔炉归属 | 放入原料和燃料后等待烧炼完成，确认 Smelting 归属（燃料增效、二次冶炼）生效 | |
| 酿造归属 | 分别用点击、Shift 点击、数字键和拖拽放入材料，确认 Alchemy 经验归属正确 | |
| 锻造窗口 | 修复一件装备并取出；关闭窗口时输入物品归还 | |
| 分解窗口 | 分解一件装备并取出；关闭窗口时输入物品归还 | |
| 窗口物品守恒 | 背包已满时关闭、窗口打开时断线重连，确认物品不丢失、不复制 | |
| 战斗经验 | 剑、斧、重锤、长矛和空手各攻击一次，确认对应技能获得经验 | |
| 插件重载 | 重启服务器，确认技能数据保留 | |

## 阶段 1：SDK 0.3.1（WIT 0.2.1）— 已跳过

> 当前分支已直接切换到 WIT `0.3.0`（`feat/v0.3-plugin-api` @ `a9c9933`），按路线图约定跳过本阶段。

- [-] ~~升级依赖与 `Cargo.lock`，预计不改源码。~~（跳过）
- [-] ~~更新 `README.md`、`AGENTS.md`、`.coderabbit.yaml` 中的版本号。~~（跳过，已在阶段 2 直接更新为 WIT 0.3.0）
- [-] ~~确认熔炉绕过方案仍正常（此版本的事件顺序未变）。~~（跳过）

若 0.3 先发布，可跳过本阶段。

**完成标准**：AGENTS.md 的四条命令通过，插件能在 0.3.1 服务器加载。

## 阶段 2：切换到 WIT 0.3.0

- [x] 依赖改为固定 `rev` 的 git 依赖（`a9c9933ea5eccaca0c4aa6a481848c4fc3d43cad`）；上游发版后换回 crates.io 精确版本。
- [x] **移除熔炉经验加成（Understanding the Art）及绕过方案**：上游 `FurnaceExtractEvent` 仍写死 `exp_gained = 0.0` 且事件顺序改为发经验后再触发提取事件，经维护者决定直接移除 `Understanding the Art` 子技能以及 `furnace_extract_event.rs`、`player_exp_change_event.rs`、`pending_extract` 追踪状态，不再维护点击串联经验的绕过逻辑。
- [x] 复查事件优先级。`BlockDropItem`、`EntityShootBow`、`ProjectileLaunch` 使用 `Highest`，会最后执行，符合预期；将带持久化/世界副作用的阻塞处理器（`EntityDamage`、`EntityDamageByEntity`、`PlayerHarvestBlock`、`RightClickBlock`）提升至 `Highest`，避免在其他插件取消事件前误发经验或改写方块；其余无副作用的数值修正处理器（`BrewingStart`、`FurnaceBurn`）与自定义菜单点击处理器（`MenuInventoryClick`）保留 `Normal`。
- [x] 更新所有文档中的 WIT 版本（`README.md`、`AGENTS.md`、`.coderabbit.yaml`），并在发布工作流（`release.yml`、`nightly.yml`、`canary.yml`）的发布说明写明所需的最低服务器版本（支持 WIT `pumpkin:plugin@0.3.0`）。

**完成标准**：四条命令通过；插件能在 0.3 服务器加载；阶段 0 的基线逐项复测一致（游戏内验证待维护者执行）。

## 阶段 3：重构锻造与分解窗口

`forging/window.rs`（1614 行）和 `salvage/window.rs`（1491 行）大量代码在手动处理点击拦截、物品归还和并发状态，0.3 已由服务器提供对应能力：

| 现在 | 0.3 |
| --- | --- |
| 按 `raw_slot` 分类并取消点击 | 槽位策略：填充格 `Locked`，按钮 `Button(id)` |
| 关闭时手动归还物品，离线则排队 | `ReturnSlot(true)` 用于输入，`ReturnSlot(false)` 用于只取的输出 |
| 整体改写窗口库存来提交结果 | `Inventory::apply_checked`，快照不符则整体拒绝 |
| `open_gui` 后用 `has_open_inventory` 猜测结果 | `try_open_gui` 返回 `Option<InventoryView>` |
| 改写共享库存刷新按钮 | `InventoryView::patch_display` |
| 用窗口类型 `Generic9x3` 识别自家窗口 | 点击、关闭详情中的 `gui_id` / `view_id` |

- [x] 先迁移锻造，验证后再迁移分解，并提取共用部分（`src/ui/chest_window.rs`，见 `d0b8e00` / `7128203`）。
- [x] 槽位策略必须在打开窗口前设置，归还槽必须为空，且窗口只能有一个查看者。
- [x] 处理 `TransactionError::Busy`：放弃本次操作并刷新，不能消耗材料。
- [x] 确认归还由服务器接管后，再删除 `pending_returns`。

**重点测试（防止丢失或复制物品）**：背包已满时关闭、锻造途中断线、死亡、窗口被替换、Shift 点击、数字键交换、拖拽、连点按钮（待维护者游戏内验证）。

**完成标准**：上述场景物品守恒；两个窗口不再自行实现归还逻辑。

## 阶段 4：启用方块掉落功能

前置：[#5433](https://github.com/Pumpkin-MC/Pumpkin/pull/5433) 合入。它提供破坏方块的玩家，并接受对掉落列表的修改。查询时该 PR 与目标分支有冲突，需要先 rebase。

rummo 侧代码大多已写好，只是从未在游戏内生效：

- [ ] 生存模式 Tree Feller（`tree_feller.rs`、`block_break_event.rs`）
- [ ] Mining 双倍与三倍掉落（`drop_multiplier_service.rs`）
- [ ] 自动熔炼附魔
- [ ] Herbalism 双倍掉落与 Green Terra 三倍掉落（`double_drops.rs`、`green_terra.rs`）
- [ ] Green Thumb 自动补种（`green_thumb.rs`）
- [ ] Excavation 宝藏（`block_drop_item_event.rs`）
- [ ] 逐项验证后删除对应 `FIXME(pumpkin-upstream)`，并更新 README 与 wiki

**完成标准**：每项都在游戏内验证；爆炸、树叶凋落等无玩家的掉落不受影响；潜影盒等带内容的方块不会复制物品。

## 阶段 5：命令与背包操作收尾

- [x] 技能参数改用 `CommandNode::choices`，由服务器校验和补全（覆盖全部 16 个主技能，不包含派生子技能）。
- [x] 子命令权限改用 `require_permission`（`/rummo settings` 与四个管理子命令交由服务端校验与补全过滤，同时移除管理命令硬编码的 OP 等级判断，`/rummo help` 同步按权限节点过滤）。
- [x] 改用 `try_register_command`，命令冲突或注册失败时返回带命令名的明确错误，不再静默吞掉。
- [x] 用 `transfer_to` 替换缴械（`disarm.rs`）的手动移除/写入/回滚逻辑；用 `apply_checked`（`SlotEditBatch`）替换 Green Thumb 与 Shroom Thumb 主背包（0..36 槽位）的先读后写扣除（Shroom Thumb 两种蘑菇均在主背包时合并为单次双槽原子事务；0.3 的 `Inventory::apply_checked` 不覆盖 40 号副手槽，副手分支保留 `PlayerInventory` 读写并附注释说明）。
- [x] 用 `inventory-drag-details` 准确判断酿造台（仅 3 号原料槽）与熔炉（仅 0 号原料槽 / 1 号燃料槽）的拖拽目标槽位，忽略纯玩家背包内拖拽及自定义 GUI 拖拽。

**完成标准**：现有命令和权限节点保持兼容（游戏内验证待维护者执行）。

## 阶段 6：暂缓，持续关注

| 上游工作 | 与 rummo 的关系 |
| --- | --- |
| [#5143](https://github.com/Pumpkin-MC/Pumpkin/pull/5143) 区域与实体调度 | 区域 tick 已合入 `master`，默认关闭。该 PR 下延迟任务默认无权访问任何区域，会影响破裂流血、Tree Feller、补种等 |
| [#5443](https://github.com/Pumpkin-MC/Pumpkin/pull/5443) 批量方块读写（草案） | 可减少 Tree Feller 扫描时的逐方块调用 |
| [#5488](https://github.com/Pumpkin-MC/Pumpkin/pull/5488) 虚拟工作台与统一配方 | 可能简化 Alchemy 自定义配方 |

## 仍需上游解决的绕过方案

以下问题在 0.3 分支上依然存在，升级后 `FIXME` 要保留：

| 问题 | 影响 | 建议 |
| --- | --- | --- |
| 玩家射箭和射弩不触发 `EntityShootBowEvent`（弩目前只有怪物会触发） | Archery、Crossbows 经验不生效 | 向上游提 issue 或 PR |
| `EntityDamageByEntityEvent.cause` 是调试格式字符串 | 战斗归因依赖字符串解析，上游改名即失效 | 提议改为 `damage-type` 类型 |
| 附魔 `exclusive_set` 只存储、不校验 | 自动熔炼的互斥只在 rummo 窗口内有效 | 提议接入铁砧与附魔台 |

## 风险

| 风险 | 应对 |
| --- | --- |
| 0.3 接口在合入前继续变动 | 固定 `rev`，由阶段 0 的 CI 提前发现 |
| 0.3 发布时间未知 | `main` 留在 0.2.x，0.3 工作留在分支 |
| 窗口重构造成物品丢失或复制 | 锻造、分解分开提交，按守恒场景逐项测试 |
| 行为变化不触发编译错误 | 每次升级都复测阶段 0 的基线 |
