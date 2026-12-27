pub(crate) mod auto_smelt;

use pumpkin_plugin_api::enchantment::{AttributeModifierSlot, EnchantmentBuilder};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Context, ItemStack, Result as PluginResult};

/// Declarative metadata for a custom enchantment registered by Rummo.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CustomEnchantmentSpec {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) max_level: u32,
    pub(crate) anvil_cost: u32,
    pub(crate) supported_items: &'static str,
    pub(crate) weight: u32,
    pub(crate) slots: &'static [AttributeModifierSlot],
    pub(crate) exclusive_with: &'static [&'static str],
}

impl CustomEnchantmentSpec {
    /// Converts this specification into a Pumpkin [`EnchantmentBuilder`].
    pub(crate) fn builder(&self) -> EnchantmentBuilder {
        EnchantmentBuilder::new(self.id, TextComponent::text(self.display_name))
            .max_level(self.max_level)
            .anvil_cost(self.anvil_cost)
            .supported_items(self.supported_items)
            .weight(self.weight)
            .slots(self.slots.iter().copied())
            // FIXME(pumpkin-upstream): Pumpkin's `EnchantmentManager` currently stores
            // `exclusive_set` without enforcing it in vanilla anvil or enchanting-table handlers,
            // so mutual exclusion is only enforced in Rummo's own UIs until upstream wires
            // `EnchantmentManager` into anvil/enchanting compatibility checks.
            .exclusive_set(self.exclusive_with.iter().copied())
    }

    /// Returns whether `stack` currently carries this custom enchantment.
    pub(crate) async fn is_present_on(&self, stack: &ItemStack) -> bool {
        stack.has_custom_enchantment(self.id.to_owned()).await
    }

    /// Applies this custom enchantment to `stack`, clamping `level` into `1..=self.max_level`.
    pub(crate) async fn apply_to(&self, stack: &ItemStack, level: u32) {
        stack
            .add_custom_enchantment(self.id.to_owned(), level.clamp(1, self.max_level))
            .await;
    }
}

/// Registry of all custom enchantments provided by Rummo.
///
/// Adding a new custom enchantment only requires creating its module under `src/enchantments/`
/// and appending its [`CustomEnchantmentSpec`] here.
pub(crate) const ALL: &[&CustomEnchantmentSpec] = &[&auto_smelt::SPEC];

/// Registers every custom enchantment in [`ALL`] with the server, skipping any IDs that are
/// already registered so plugin reloads remain idempotent.
pub(crate) async fn register_all(context: &Context) -> PluginResult<()> {
    let manager = context.get_enchantment_manager();
    for spec in ALL {
        if manager.has(spec.id).await {
            continue;
        }
        spec.builder().register(&manager).await.map_err(|error| {
            format!(
                "Failed to register custom enchantment '{}': {error}",
                spec.id
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn validate_spec(spec: &CustomEnchantmentSpec) -> Result<(), &'static str> {
        let Some((namespace, path)) = spec.id.split_once(':') else {
            return Err("enchantment id must be namespaced");
        };
        if namespace != "rummo" || path.is_empty() || path.chars().any(char::is_whitespace) {
            return Err("enchantment id must use the rummo namespace with a non-empty path");
        }
        if spec.display_name.trim().is_empty() {
            return Err("display_name cannot be empty");
        }
        if spec.max_level == 0 {
            return Err("max_level must be at least 1");
        }
        if spec.weight == 0 {
            return Err("weight must be at least 1");
        }
        if spec.supported_items.trim().is_empty() {
            return Err("supported_items cannot be empty");
        }
        if spec.slots.is_empty() {
            return Err("slots cannot be empty");
        }
        let mut seen_exclusives = BTreeSet::new();
        for &exclusive in spec.exclusive_with {
            if exclusive.trim().is_empty() || exclusive == spec.id {
                return Err("exclusive_with entry must be non-empty and not self-referential");
            }
            if !seen_exclusives.insert(exclusive) {
                return Err("exclusive_with must not contain duplicates");
            }
        }
        Ok(())
    }

    #[test]
    fn all_registered_enchantments_have_unique_valid_specs() {
        assert!(!ALL.is_empty());
        let mut ids = BTreeSet::new();
        for spec in ALL {
            assert_eq!(validate_spec(spec), Ok(()), "invalid spec {}", spec.id);
            assert!(ids.insert(spec.id), "duplicate enchantment id {}", spec.id);
        }
    }
}
