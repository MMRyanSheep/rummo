# 弩术

使用原版弩发射箭矢命中生物或玩家即可获得弩术经验。射击距离越远，获得的距离倍率越高。

## 经验获取

当玩家使用原版弩射出的箭矢对其他玩家或生物（不含自身与盔甲架）造成 `Arrow` 类型伤害时，系统会结合伤害与发射位置到受击目标的 3D 欧氏距离结算弩术经验：

- 距离倍率：`1.0 + (min(distance, max_distance) / max_distance) * (max_distance_multiplier - 1.0)`（默认 0 格为 `1.0x`，每增加 1 格 `+0.025x`，50 格及以上封顶 `2.25x`）
- 命中玩家（PvP）：`floor(min(damage, max_damage) * multiplier * distance_multiplier)`
- 命中生物（PvE）：`floor(min(damage, max_damage) * multiplier * distance_multiplier * 0.5)`
- 多重射击射出的多支箭矢与穿透触发的多次命中均会按各自记录的发射位置结算经验。
- 烟花火箭爆炸、弓或非原版自定义武器射出的箭矢，以及穿过传送门跨维度命中的箭矢均不会结算弩术经验。

## 可配置项

以下设置位于 `crossbows.toml` 中，修改后重启服务器生效。

### `[experience]`

| 配置项 | 默认值 | 说明 |
| --- | ---: | --- |
| `multiplier` | `1.0` | 弩箭伤害转经验的基础倍率（先于距离与 PvE 缩放计算，设为 `0.0` 可关闭） |
| `max_damage` | `100.0` | 单次命中计入弩术经验的最大伤害上限（先于距离与 PvE 缩放计算） |
| `max_distance` | `50.0` | 达到最高距离倍率所需的 3D 距离格数（设为 `0.0` 可关闭距离加成） |
| `max_distance_multiplier` | `2.25` | 达到或超过 `max_distance` 格时的最高距离倍率（不小于 `1.0`） |
