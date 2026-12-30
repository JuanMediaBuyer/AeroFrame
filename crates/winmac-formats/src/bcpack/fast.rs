//! The `fast-bcpack` decoder beside ours ([`super::decode`]): all 16 lanes
//! stepped at once in AVX2, a scalar path without it. Not the default: under
//! Rosetta the AVX2 lanes are no faster than ours but for BC6H and BC7, and
//! slower than [`super::burst`] but for BC6H ([`super::decoder`]).
//!
//! Where both take a stream they give the same bytes (`parity`). They differ
//! in what they refuse: `fast-bcpack` checks that every lane ends in a legal
//! state, which ours does not, and ours refuses streams of very short
//! fragments that `fast-bcpack` reads. So a stream `fast-bcpack` refuses is
//! ours to decode or to refuse ([`super::decode`]): nothing that decoded
//! before stops decoding, and an error leaves the destination as before.

use super::TABLES_SIZE;
use fast_bcpack::Error;

/// The constant tables as `fast-bcpack` reads them, from the file [`super::Tables::parse`] reads.
pub(super) fn tables(bytes: &[u8], old_bc7: bool) -> Result<fast_bcpack::Tables, Error> {
    if !old_bc7 || bytes.len() != TABLES_SIZE {
        return fast_bcpack::Tables::parse(bytes);
    }
    // The old reading of the BC7 dictionary (`super::old_bc7_reading`): the
    // first index word skipped, the last index zero.
    const INDICES: usize = 50 + 2;
    const ENTRY: usize = INDICES + 32 * 2;
    let mut bytes = bytes.to_vec();
    for entry in bytes[TABLES_SIZE - 255 * ENTRY..].chunks_exact_mut(ENTRY) {
        entry.copy_within(INDICES + 2.., INDICES);
        entry[ENTRY - 2..].fill(0);
    }
    fast_bcpack::Tables::parse(&bytes)
}

/// Unpacks `src` into `dst` (as [`super::decode`]); false, with `dst` as it
/// was, for a stream it refuses.
pub(super) fn decode(bc: u8, src: &[u8], dst: &mut [u8], tables: &fast_bcpack::Tables) -> bool {
    fast_bcpack::decode(bc, src, dst, tables).is_ok()
}

#[cfg(test)]
#[path = "parity.rs"]
mod parity;
