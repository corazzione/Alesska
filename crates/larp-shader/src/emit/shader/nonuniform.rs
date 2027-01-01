//! Adapted from ka1qux/clancy-larp d2050385 (CLANCY_HEAP_NONUNIFORM).
//! The workaround is program-specific. Forcing every dynamic index can
//! crash the driver on other generations of Radeon hardware.

use super::super::{bitcode::V, by_hash, lower};
use std::sync::OnceLock;

const RDNA2_PROGRAMS: [u64; 2] = [
    0x3e28_ebd6_128b_d351, // projected decals
    0x3e7c_51f5_a390_d0f0, // indirect lighting (larpcity #847)
];

struct Policy {
    include_default: bool,
    hashes: Vec<u64>,
}

impl Policy {
    fn parse(value: &str) -> Self {
        let value = value.trim().to_ascii_lowercase();
        let mut hashes = Vec::new();
        let mut include_default = false;
        match value.as_str() {
            "off" | "0" | "none" | "false" | "no" => {}
            "on" | "1" | "true" | "yes" => hashes.extend_from_slice(&RDNA2_PROGRAMS),
            list => {
                for item in list.split(',').map(str::trim) {
                    if item == "default" {
                        include_default = true;
                    } else {
                        let digits = item.strip_prefix("0x").unwrap_or(item);
                        if digits.len() == 16
                            && digits.bytes().all(|b| b.is_ascii_hexdigit())
                            && let Ok(hash) = u64::from_str_radix(digits, 16)
                        {
                            hashes.push(hash);
                        }
                    }
                }
                // An empty or misspelled override keeps the host's conservative default.
                include_default |= hashes.is_empty();
            }
        }
        Self {
            include_default,
            hashes,
        }
    }

    fn applies(&self, hash: u64, amd: bool, rdna2: bool) -> bool {
        hash != 0
            && ((self.include_default && RDNA2_PROGRAMS.contains(&hash) && amd && rdna2)
                || self.hashes.contains(&hash))
    }
}

pub(super) fn for_index(index: V, per_lane: bool) -> bool {
    if per_lane || matches!(index, V::Const(_)) {
        return per_lane;
    }
    static POLICY: OnceLock<Policy> = OnceLock::new();
    let policy = POLICY
        .get_or_init(|| Policy::parse(&std::env::var("LARP_HEAP_NONUNIFORM").unwrap_or_default()));
    policy.applies(
        by_hash::current_hash(),
        lower::host_is_amd(),
        lower::host_is_rdna2(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECALS: u64 = RDNA2_PROGRAMS[0];
    const LIGHTING: u64 = RDNA2_PROGRAMS[1];
    const OTHER: u64 = 0x3592_426e_3e91_42d8;

    #[test]
    fn constant_indices_and_explicit_lane_flags_are_preserved() {
        for program in RDNA2_PROGRAMS {
            let _guard = by_hash::enter_hash(program);
            assert!(!for_index(V::Const(0), false));
            assert!(for_index(V::Const(0), true));
            assert!(for_index(V::Inst(0), true));
        }
    }

    #[test]
    fn defaults_are_specific_to_rdna2_programs_and_generation() {
        for value in ["", " Default ", "all", "3e28ebd6", "invalid"] {
            let policy = Policy::parse(value);
            for program in RDNA2_PROGRAMS {
                assert!(policy.applies(program, true, true));
                assert!(!policy.applies(program, true, false));
                assert!(!policy.applies(program, false, true));
            }
            assert!(!policy.applies(OTHER, true, true));
        }
    }

    #[test]
    fn explicit_programs_replace_or_extend_the_default() {
        assert!(!Policy::parse("OFF").applies(DECALS, true, true));
        assert!(!Policy::parse("OFF").applies(LIGHTING, true, true));
        let forced = Policy::parse("1");
        assert!(forced.applies(DECALS, false, false));
        assert!(forced.applies(LIGHTING, false, false));
        assert!(!forced.applies(OTHER, true, true));
        let one = Policy::parse("0X3592426E3E9142D8, garbage");
        assert!(one.applies(OTHER, false, false));
        assert!(!one.applies(DECALS, true, true));
        let both = Policy::parse("default, 3592426e3e9142d8, 0000000000000000");
        assert!(both.applies(DECALS, true, true));
        assert!(both.applies(LIGHTING, true, true));
        assert!(!both.applies(DECALS, false, false));
        assert!(both.applies(OTHER, true, false));
        assert!(!both.applies(0, true, true));
    }
}
