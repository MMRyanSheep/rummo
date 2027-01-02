use serde::Deserialize;

pub(crate) type AbilityMask = u64;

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
    pub(crate) const fn bit(self) -> AbilityMask {
        1 << (self as u8)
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

const _: () = {
    assert!(AbilityId::ALL.len() <= AbilityMask::BITS as usize);
    let mut i = 0;
    while i < AbilityId::ALL.len() {
        assert!(AbilityId::ALL[i].index() == i);
        let expected: AbilityMask = 1 << i;
        assert!(AbilityId::ALL[i].bit() == expected);
        i += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ability_id_bits_are_unique_and_match_all_indices() {
        assert!(AbilityId::COUNT <= AbilityMask::BITS as usize);
        let mut seen: AbilityMask = 0;
        for (idx, &ability) in AbilityId::ALL.iter().enumerate() {
            assert_eq!(ability.index(), idx);
            let bit = ability.bit();
            assert_eq!(bit, 1 << idx);
            assert_eq!(seen & bit, 0, "duplicate bit for {ability:?}");
            seen |= bit;
        }
        assert_eq!(seen.count_ones() as usize, AbilityId::COUNT);
    }
}
