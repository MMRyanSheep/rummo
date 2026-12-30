# 箭术

使用原版弓发射箭矢命中生物或玩家即可获得箭术经验。弩（Crossbow）不会获得箭术经验。

## 经验获取

当玩家射出的箭矢对其他玩家或生物（不含自身与盔甲架）造成 `Arrow` 类型伤害时，系统会结合伤害与拉弓蓄力系数（来自 `EntityShootBowEvent` 的 `force`，限制在 `0.0..=1.0`）结算箭术经验：

- 命中玩家（PvP）：`floor(min(damage, max_damage) * multiplier * force_multiplier)`
- 命中生物（PvE）：`floor(min(damage, max_damage) * multiplier * force_multiplier * 0.5)`
- 若蓄力系数低于 `min_force`，或使用的是弩或非原版自定义武器，则不结算经验。

## 可配置项

以下设置位于 `archery.toml` 中，修改后重启服务器生效。

### `[experience]`

| 配置项 | 默认值 | 说明 |
| --- | ---: | --- |
| `multiplier` | `1.0` | 箭矢伤害转经验的基础倍率（先于蓄力与 PvE 缩放计算，设为 `0.0` 可关闭） |
| `max_damage` | `100.0` | 单次命中计入箭术经验的最大伤害上限（先于蓄力与 PvE 缩放计算） |
| `min_force` | `0.0` | 获得经验所需的最低拉弓蓄力系数（范围 `0.0` 至 `1.0`） |
