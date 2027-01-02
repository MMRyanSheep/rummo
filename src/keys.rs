/// Zero-copy wrapper around a Minecraft / Pumpkin registry key
/// (e.g. `"minecraft:iron_axe"`, `"iron_axe"`, or `"custom:ruby_ore"`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RegistryKey<'a>(&'a str);

impl<'a> RegistryKey<'a> {
    #[inline]
    pub(crate) const fn new(raw: &'a str) -> Self {
        Self(raw)
    }

    /// Returns the unnamespaced path for vanilla (`minecraft:` or bare) keys,
    /// rejecting custom namespaces (e.g. `"custom:iron_axe"` -> `None`).
    #[inline]
    pub(crate) fn vanilla(self) -> Option<&'a str> {
        match self.0.split_once(':') {
            Some(("minecraft", path)) => Some(path),
            Some(_) => None,
            None => Some(self.0),
        }
    }

    /// Returns the normalized storage/lookup key: strips a leading `"minecraft:"` prefix
    /// while preserving custom namespaces (e.g. `"custom:ruby_ore"` stays `"custom:ruby_ore"`).
    #[inline]
    pub(crate) fn normalized(self) -> &'a str {
        self.vanilla().unwrap_or(self.0)
    }

    /// Reports whether this key refers to vanilla air (`"minecraft:air"` or `"air"`).
    #[inline]
    pub(crate) fn is_air(self) -> bool {
        self.vanilla() == Some("air")
    }
}

impl<'a> From<&'a str> for RegistryKey<'a> {
    #[inline]
    fn from(raw: &'a str) -> Self {
        Self(raw)
    }
}

impl<'a> From<&'a String> for RegistryKey<'a> {
    #[inline]
    fn from(raw: &'a String) -> Self {
        Self(raw.as_str())
    }
}

impl PartialEq for RegistryKey<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.normalized() == other.normalized()
    }
}

impl Eq for RegistryKey<'_> {}

#[cfg(test)]
mod tests {
    use super::RegistryKey;

    #[test]
    fn extracts_vanilla_paths_and_rejects_custom_namespaces() {
        assert_eq!(
            RegistryKey::new("minecraft:iron_axe").vanilla(),
            Some("iron_axe")
        );
        assert_eq!(RegistryKey::new("iron_axe").vanilla(), Some("iron_axe"));
        assert_eq!(RegistryKey::new("custom:iron_axe").vanilla(), None);
        assert_eq!(RegistryKey::new("rummo:auto_smelt").vanilla(), None);
        assert_eq!(RegistryKey::new(":iron_axe").vanilla(), None);
    }

    #[test]
    fn normalizes_vanilla_keys_while_preserving_custom_namespaces() {
        assert_eq!(RegistryKey::new("minecraft:dirt").normalized(), "dirt");
        assert_eq!(RegistryKey::new("dirt").normalized(), "dirt");
        assert_eq!(
            RegistryKey::new("custom:ruby_ore").normalized(),
            "custom:ruby_ore"
        );
        assert_eq!(
            RegistryKey::new("minecraft:custom:weird").normalized(),
            "custom:weird"
        );
    }

    #[test]
    fn detects_only_vanilla_air() {
        assert!(RegistryKey::new("minecraft:air").is_air());
        assert!(RegistryKey::new("air").is_air());
        assert!(!RegistryKey::new("custom:air").is_air());
        assert!(!RegistryKey::new("minecraft:cave_air").is_air());
    }

    #[test]
    fn compares_equality_on_normalized_keys() {
        assert_eq!(RegistryKey::new("minecraft:coal"), RegistryKey::new("coal"));
        assert_eq!(
            RegistryKey::new("custom:coal"),
            RegistryKey::new("custom:coal")
        );
        assert_ne!(
            RegistryKey::new("custom:coal"),
            RegistryKey::new("minecraft:coal")
        );
        assert_ne!(
            RegistryKey::new("custom:coal"),
            RegistryKey::new("other:coal")
        );

        let owned = String::from("minecraft:diamond");
        let from_string: RegistryKey<'_> = (&owned).into();
        let from_str: RegistryKey<'_> = "diamond".into();
        assert_eq!(from_string, from_str);
    }
}
