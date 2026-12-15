---
id: rummo-config
paths:
  - "config/**/*.toml"
---

Keep `config/lang/en_us.toml` and `config/lang/zh_cn.toml` aligned on keys and placeholders. Check the reviewed revision's src/config.rs and docs/configuration.md for recovery behavior. Flag incompatible new required fields and newly destructive writes, even when the parse failure predates the diff.
