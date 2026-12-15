# Add a config file

Background: [configuration.md](../configuration.md).

1. Create `config/<name>.toml` with a comment on every key.
2. Follow `MiningEffects::load` in `src/skills/mining/effects.rs`: embed the file with `include_str!`, deserialize it into
   a struct with `#[serde(default)]`, and call `crate::config::load` with a validation closure.
3. Validate every value that could misbehave later, such as non-finite numbers, zero divisors and chances outside 0 to 1.
   The error message is logged, so name the key and the allowed range.
4. Call `load` from `on_load` with a path inside the plugin data folder.
5. Add tests that the bundled default loads and that invalid values are rejected.
6. Add the file to the table in [configuration.md](../configuration.md#files).

When adding a key to an **existing** file, give it a default. Otherwise installed configs become invalid and are reset.
