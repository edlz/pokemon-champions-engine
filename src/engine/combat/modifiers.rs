//! Chain-modifier helpers in 12-bit fixed-point (multiply by 4096).
//!
//! Composition: `M'' = ((M * M') + 2048) >> 12`
//! Apply:       `value' = tr((tr(value * M) + 2047) / 4096)` where `tr` is u32 truncation.
//! u64 is used during composition for multiplication headroom.

pub(crate) const CHAIN_MOD_IDENT: u64 = 4096;

#[inline]
pub(crate) fn single_mod(num: u64, den: u64) -> u64 {
    (num * 4096) / den
}

#[inline]
pub(crate) fn chain_mod(current_mod: u64, num: u64, den: u64) -> u64 {
    let next = single_mod(num, den);
    ((current_mod * next) + 2048) >> 12
}

#[inline]
pub(crate) fn apply_mod(base: u32, modifier: u64) -> u32 {
    let prod = ((base as u64).wrapping_mul(modifier)) & 0xFFFF_FFFF;
    (((prod + 2047) / 4096) & 0xFFFF_FFFF) as u32
}
