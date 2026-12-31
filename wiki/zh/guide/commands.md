# 指令

## 玩家指令

| 指令 | 作用 |
| --- | --- |
| `/rummo` | 查看插件作者与版本 |
| `/rummo help` | 列出你可以使用的指令 |
| `/rummo settings` | 列出所有个人可配置项及可点击的 `[true]` / `[false]` 按钮 |
| `/rummo settings <setting>` | 查看该设置的简介与当前状态 |
| `/rummo settings <setting> <true\|false>` | 更改该个人设置（当前支持 `showBossBar`） |
| `/<技能>` | 查看自己对应技能的详细面板（等级、经验、子技能与实时数值） |

可用的技能指令包括：`/mining`、`/woodcutting`、`/herbalism`、`/excavation`、`/axes`、`/swords`、`/maces`、`/spears`、`/archery`、`/crossbows`、`/tridents`、`/unarmed`、`/acrobatics`、`/forging`、`/alchemy`、`/taming`、`/salvage`、`/smelting`。

## 管理员指令

需要 2 级及以上 OP 权限以及对应权限节点。目标必须是一名在线玩家。

| 指令 | 作用 |
| --- | --- |
| `/rummo setexp <玩家> <技能> <经验>` | 设置本级经验，超出部分会继续升级 |
| `/rummo addexp <玩家> <技能> <经验>` | 增加经验 |
| `/rummo setlevel <玩家> <技能> <等级>` | 设置等级（1 级至等级上限） |
| `/rummo addlevel <玩家> <技能> <级数>` | 增加等级，最多到等级上限 |

`<技能>` 填写以下 ID：

| ID | 技能 |
| --- | --- |
| `mining` | 挖矿 |
| `woodcutting` | 伐木 |
| `herbalism` | 草药学 |
| `excavation` | 挖掘 |
| `axes` | 斧技 |
| `swords` | 剑术 |
| `maces` | 重锤 |
| `spears` | 长矛 |
| `archery` | 箭术 |
| `crossbows` | 弩术 |
| `tridents` | 三叉戟 |
| `unarmed` | 空手 |
| `acrobatics` | 杂技 |
| `forging` | 锻造 |
| `alchemy` | 炼金 |
| `taming` | 驯兽 |

直接修改等级时会保留本级经验；如果超过目标等级的上限，则减少到差 1 点升级。
