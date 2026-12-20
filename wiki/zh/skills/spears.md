# 长矛

使用长矛攻击存活的生物可获得长矛经验并解锁被动战斗效果（**长矛精通**与**蓄势**）。主动技能尚未实装。

## 经验获取

使用任意原版长矛（木、石、铜、铁、金、钻石、下界合金长矛）攻击存活的生物即可获得经验：

- **普通近战攻击**：需主手持长矛。
- **长矛攻击（`spear`）**：主手或副手持长矛均可触发。

计算方式基于[战斗经验](/zh/guide/getting-started#战斗经验)（基于附加长矛精通伤害前的原始伤害），对单次伤害截断至 `100` 点后计算基础经验，再乘以 **5 倍**倍率：

- **对玩家（PVP）**：`floor(min(伤害, 100)) × 5`，单次最高 **500 XP**。
- **对其他生物（PVE）**：`floor(min(伤害, 100) × 0.5) × 5`，单次最高 **250 XP**。

限制条件：

- 对自己造成的伤害、非存活实体以及盔甲架不给经验，也不触发被动效果。
- 攻击被对方[剑术反击](/zh/skills/swords#反击)抵消时不给经验，也不触发被动效果。

## 被动效果

### 长矛精通（Spear Mastery）

为每次长矛命中附加固定额外伤害；对玩家攻击时应用 `pvp_multiplier` 倍率缩放（默认 `0.5×`）。

**5 级**解锁，之后按一次函数线性成长并在上限处封顶（默认 99 级达到 PvE `+3.20 HP` / PvP `+1.60 HP`）：

`额外伤害 = min(base_damage + (level - unlock_level) × damage_multiplier, max_damage)`

默认参数（`unlock_level = 5`、`base_damage = 0.4`、`damage_multiplier = 0.03`、`max_damage = 3.2`、`pvp_multiplier = 0.5`）：
- 5 级：`+0.40 HP`（PvE）/ `+0.20 HP`（PvP）
- 50 级：`+1.75 HP`（PvE）/ `+0.88 HP`（PvP）
- 99 级及以上：`+3.20 HP`（PvE）/ `+1.60 HP`（PvP）

### 蓄势（Momentum）

长矛命中时有概率为尚未处于速度状态的攻击者施加**速度 III**效果。

**1 级**解锁，触发概率（`5% → 50%`）与持续时间（`2s → 20s`）均按一次函数线性成长并在上限处封顶（默认 91 级满额）：

- `触发概率 = min(base_chance + (level - unlock_level) × chance_multiplier, max_chance)`
- `持续时间 = min(base_duration_ticks + (level - unlock_level) × duration_multiplier_ticks, max_duration_ticks)`

默认参数（`unlock_level = 1`、`base_chance = 0.05`、`chance_multiplier = 0.005`、`max_chance = 0.50`、`base_duration_ticks = 40`、`duration_multiplier_ticks = 4`、`max_duration_ticks = 400`、`amplifier = 2`）：
- 1 级：`5.00%` 概率，持续 **2 秒**（40 ticks）
- 51 级：`30.00%` 概率，持续 **12 秒**（240 ticks）
- 91 级及以上：`50.00%` 概率，持续 **20 秒**（400 ticks）

## 可配置项

可在 `spears.toml` 中调整两项被动参数：

- `[spear_mastery]`：`unlock_level`、`base_damage`、`damage_multiplier`、`max_damage`、`pvp_multiplier`。
- `[momentum]`：`unlock_level`、`base_chance`、`chance_multiplier`、`max_chance`、`base_duration_ticks`、`duration_multiplier_ticks`、`max_duration_ticks`、`amplifier`。

升级所需经验和经验条的设置见[新手入门](/zh/guide/getting-started#可配置项)。
