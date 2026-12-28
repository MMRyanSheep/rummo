use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum AbilityId {
    SuperBreaker = 0,
    Berserk = 1,
    TreeFeller = 2,
    GreenTerra = 3,
    GigaDrillBreaker = 4,
}

impl AbilityId {
    pub(crate) const COUNT: usize = 5;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::SuperBreaker,
        Self::Berserk,
        Self::TreeFeller,
        Self::GreenTerra,
        Self::GigaDrillBreaker,
    ];

    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub(crate) const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    pub(crate) const fn name_key(self) -> &'static str {
        match self {
            Self::SuperBreaker => "ability.super_breaker.name",
            Self::Berserk => "ability.berserk.name",
            Self::TreeFeller => "ability.tree_feller.name",
            Self::GreenTerra => "ability.green_terra.name",
            Self::GigaDrillBreaker => "ability.giga_drill_breaker.name",
        }
    }
}
