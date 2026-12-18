# 重锤

手持重锤攻击存活的生物可获得重锤经验并解锁被动战斗效果（**致残**与**粉碎**）。主动技能尚未实装。

## 经验获取

主手持原版重锤（`minecraft:mace`）攻击存活的生物即可获得经验，**普通近战攻击**与**重锤猛击**（`mace_smash`）均计入经验。

计算方式遵循[战斗经验](/zh/guide/getting-started#战斗经验)（基于附加粉碎伤害前的原始伤害），并对单次伤害设置上限：

- **单次计入伤害上限**：`100` 点（在 PVE 折半之前截断）。
- **对玩家（PVP）**：`floor(min(伤害, 100))`，单次最高 **100 XP**。
- **对其他生物（PVE）**：`floor(min(伤害, 100) × 0.5)`，单次最高 **50 XP**。

限制条件：

- 对自己造成的伤害、非存活实体以及盔甲架不给经验，也不触发被动效果。
- 攻击被对方[剑术反击](/zh/skills/swords#反击)抵消时不给经验，也不触发被动效果。

## 被动效果

### 致残（Cripple）

重锤命中时有概率对尚未处于缓慢状态的存活目标施加**缓慢**效果：

- **对玩家（PvP）**：缓慢 II，持续 **1 秒**（20 ticks）。
- **对生物（PvE）**：缓慢 III，持续 **1.5 秒**（30 ticks）。

**5 级**解锁，之后按一次函数线性成长并在上限处封顶（默认 80 级达到 `33%`）：

`触发概率 = min(base_chance + (level - unlock_level) × chance_multiplier, max_chance)`

默认参数（`unlock_level = 5`、`base_chance = 0.10`、`chance_multiplier = 0.0031`、`max_chance = 0.33`）：
- 5 级：`10.00%`
- 40 级：`20.85%`
- 80 级及以上：`33.00%`

### 粉碎（Crush）

为每次重锤命中附加固定额外伤害；对玩家攻击时应用 `pvp_multiplier` 倍率缩放（默认 `0.5×`）。

**10 级**解锁，之后按一次函数线性成长并在上限处封顶（默认 90 级达到 PvE `+4.5 HP` / PvP `+2.25 HP`）：

`额外伤害 = min(base_damage + (level - unlock_level) × damage_multiplier, max_damage)`

默认参数（`unlock_level = 10`、`base_damage = 1.5`、`damage_multiplier = 0.0375`、`max_damage = 4.5`、`pvp_multiplier = 0.5`）：
- 10 级：`+1.50 HP`（PvE）/ `+0.75 HP`（PvP）
- 50 级：`+3.00 HP`（PvE）/ `+1.50 HP`（PvP）
- 90 级及以上：`+4.50 HP`（PvE）/ `+2.25 HP`（PvP）

## 可配置项

可在 `maces.toml` 中调整两项被动参数：

- `[cripple]`：`unlock_level`、`base_chance`、`chance_multiplier`、`max_chance`、`pvp_duration_ticks`、`pvp_amplifier`、`pve_duration_ticks`、`pve_amplifier`。
- `[crush]`：`unlock_level`、`base_damage`、`damage_multiplier`、`max_damage`、`pvp_multiplier`。

升级所需经验和经验条的设置见[新手入门](/zh/guide/getting-started#可配置项)。
