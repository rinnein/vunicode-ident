//! [![github]](https://github.com/dtolnay/unicode-ident)&ensp;[![crates-io]](https://crates.io/crates/unicode-ident)&ensp;[![docs-rs]](https://docs.rs/unicode-ident)
//!
//! [github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
//! [crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
//! [docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs
//!
//! <br>
//!
//! Implementation of [Unicode Standard Annex #31][tr31] for determining which
//! `char` values are valid in programming language identifiers.
//!
//! [tr31]: https://www.unicode.org/reports/tr31/
//!
//! This crate is a better optimized implementation of the older `unicode-xid`
//! crate. This crate uses less static storage, and is able to classify both
//! ASCII and non-ASCII codepoints with better performance, 6&times; faster than
//! `unicode-xid`.
//!
//! <br>
//!
//! ## Comparison of performance
//!
//! The following table shows a comparison between five Unicode identifier
//! implementations.
//!
//! - `unicode-ident` is this crate;
//! - [`unicode-xid`] is a widely used crate run by the "unicode-rs" org;
//! - `ucd-trie` and `fst` are two data structures supported by the
//!   [`ucd-generate`] tool;
//! - [`roaring`] is a Rust implementation of Roaring bitmap.
//!
//! The *static storage* column shows the total size of `static` tables that the
//! crate bakes into your binary, measured in 1000s of bytes.
//!
//! The remaining columns show the **cost per call** to evaluate whether a
//! single `char` has the XID\_Start or XID\_Continue Unicode property,
//! comparing across different ratios of ASCII to non-ASCII codepoints in the
//! input data.
//!
//! [`unicode-xid`]: https://github.com/unicode-rs/unicode-xid
//! [`ucd-generate`]: https://github.com/BurntSushi/ucd-generate
//! [`roaring`]: https://github.com/RoaringBitmap/roaring-rs
//!
//! | | static storage | 0% nonascii | 1% | 10% | 100% nonascii |
//! |---|---|---|---|---|---|
//! | **`unicode-ident`** | 10.4 K | 0.36 ns | 0.37 ns | 0.37 ns | 0.43 ns |
//! | **`unicode-xid`** | 12.2 K | 1.63 ns | 1.70 ns | 1.82 ns | 4.56 ns |
//! | **`ucd-trie`** | 10.8 K | 1.01 ns | 0.73 ns | 0.97 ns | 1.09 ns |
//! | **`fst`** | 149 K | 22.0 ns | 21.9 ns | 20.9 ns | 10.5 ns |
//! | **`roaring`** | 66.1 K | 1.91 ns | 1.90 ns | 1.94 ns | 2.67 ns |
//!
//! Source code for the benchmark is provided in the *bench* directory of this
//! repo and may be repeated by running `cargo criterion`.
//!
//! <br>
//!
//! ## Comparison of data structures
//!
//! #### unicode-xid
//!
//! They use a sorted array of character ranges, and do a binary search to look
//! up whether a given character lands inside one of those ranges.
//!
//! ```rust
//! # const _: &str = stringify! {
//! static XID_Continue_table: [(char, char); 763] = [
//!     ('\u{30}', '\u{39}'),  // 0-9
//!     ('\u{41}', '\u{5a}'),  // A-Z
//! # "
//!     …
//! # "
//!     ('\u{e0100}', '\u{e01ef}'),
//! ];
//! # };
//! ```
//!
//! The static storage used by this data structure scales with the number of
//! contiguous ranges of identifier codepoints in Unicode. Every table entry
//! consumes 8 bytes, because it consists of a pair of 32-bit `char` values.
//!
//! In some ranges of the Unicode codepoint space, this is quite a sparse
//! representation &ndash; there are some ranges where tens of thousands of
//! adjacent codepoints are all valid identifier characters. In other places,
//! the representation is quite inefficient. A characater like `µ` (U+00B5)
//! which is surrounded by non-identifier codepoints consumes 64 bits in the
//! table, while it would be just 1 bit in a dense bitmap.
//!
//! On a system with 64-byte cache lines, binary searching the table touches 7
//! cache lines on average. Each cache line fits only 8 table entries.
//! Additionally, the branching performed during the binary search is probably
//! mostly unpredictable to the branch predictor.
//!
//! Overall, the crate ends up being about 6&times; slower on non-ASCII input
//! compared to the fastest crate.
//!
//! A potential improvement would be to pack the table entries more compactly.
//! Rust's `char` type is a 21-bit integer padded to 32 bits, which means every
//! table entry is holding 22 bits of wasted space, adding up to 3.9 K. They
//! could instead fit every table entry into 6 bytes, leaving out some of the
//! padding, for a 25% improvement in space used. With some cleverness it may be
//! possible to fit in 5 bytes or even 4 bytes by storing a low char and an
//! extent, instead of low char and high char. I don't expect that performance
//! would improve much but this could be the most efficient for space across all
//! the libraries, needing only about 7 K to store.
//!
//! #### ucd-trie
//!
//! Their data structure is a compressed trie set specifically tailored for
//! Unicode codepoints. The design is credited to Raph Levien in
//! [rust-lang/rust#33098].
//!
//! [rust-lang/rust#33098]: https://github.com/rust-lang/rust/pull/33098
//!
//! ```rust
//! pub struct TrieSet {
//!     tree1_level1: &'static [u64; 32],
//!     tree2_level1: &'static [u8; 992],
//!     tree2_level2: &'static [u64],
//!     tree3_level1: &'static [u8; 256],
//!     tree3_level2: &'static [u8],
//!     tree3_level3: &'static [u64],
//! }
//! ```
//!
//! It represents codepoint sets using a trie to achieve prefix compression. The
//! final states of the trie are embedded in leaves or "chunks", where each
//! chunk is a 64-bit integer. Each bit position of the integer corresponds to
//! whether a particular codepoint is in the set or not. These chunks are not
//! just a compact representation of the final states of the trie, but are also
//! a form of suffix compression. In particular, if multiple ranges of 64
//! contiguous codepoints have the same Unicode properties, then they all map to
//! the same chunk in the final level of the trie.
//!
//! Being tailored for Unicode codepoints, this trie is partitioned into three
//! disjoint sets: tree1, tree2, tree3. The first set corresponds to codepoints
//! \[0, 0x800), the second \[0x800, 0x10000) and the third \[0x10000,
//! 0x110000). These partitions conveniently correspond to the space of 1 or 2
//! byte UTF-8 encoded codepoints, 3 byte UTF-8 encoded codepoints and 4 byte
//! UTF-8 encoded codepoints, respectively.
//!
//! Lookups in this data structure are significantly more efficient than binary
//! search. A lookup touches either 1, 2, or 3 cache lines based on which of the
//! trie partitions is being accessed.
//!
//! One possible performance improvement would be for this crate to expose a way
//! to query based on a UTF-8 encoded string, returning the Unicode property
//! corresponding to the first character in the string. Without such an API, the
//! caller is required to tokenize their UTF-8 encoded input data into `char`,
//! hand the `char` into `ucd-trie`, only for `ucd-trie` to undo that work by
//! converting back into the variable-length representation for trie traversal.
//!
//! #### fst
//!
//! Uses a [finite state transducer][fst]. This representation is built into
//! [ucd-generate] but I am not aware of any advantage over the `ucd-trie`
//! representation. In particular `ucd-trie` is optimized for storing Unicode
//! properties while `fst` is not.
//!
//! [fst]: https://github.com/BurntSushi/fst
//! [ucd-generate]: https://github.com/BurntSushi/ucd-generate
//!
//! As far as I can tell, the main thing that causes `fst` to have large size
//! and slow lookups for this use case relative to `ucd-trie` is that it does
//! not specialize for the fact that only 21 of the 32 bits in a `char` are
//! meaningful. There are some dense arrays in the structure with large ranges
//! that could never possibly be used.
//!
//! #### roaring
//!
//! This crate is a pure-Rust implementation of [Roaring Bitmap], a data
//! structure designed for storing sets of 32-bit unsigned integers.
//!
//! [Roaring Bitmap]: https://roaringbitmap.org/about/
//!
//! Roaring bitmaps are compressed bitmaps which tend to outperform conventional
//! compressed bitmaps such as WAH, EWAH or Concise. In some instances, they can
//! be hundreds of times faster and they often offer significantly better
//! compression.
//!
//! In this use case the performance was reasonably competitive but still
//! substantially slower than the Unicode-optimized crates. Meanwhile the
//! compression was significantly worse, requiring 6&times; as much storage for
//! the data structure.
//!
//! I also benchmarked the [`croaring`] crate which is an FFI wrapper around the
//! C reference implementation of Roaring Bitmap. This crate was consistently
//! about 15% slower than pure-Rust `roaring`, which could just be FFI overhead.
//! I did not investigate further.
//!
//! [`croaring`]: https://crates.io/crates/croaring
//!
//! #### unicode-ident
//!
//! This crate is most similar to the `ucd-trie` library, in that it's based on
//! bitmaps stored in the leafs of a trie representation, achieving both prefix
//! compression and suffix compression.
//!
//! The key differences are:
//!
//! - Uses a single 2-level trie, rather than 3 disjoint partitions of different
//!   depth each.
//! - Uses significantly larger chunks: 512 bits rather than 64 bits.
//! - Compresses the XID\_Start and XID\_Continue properties together
//!   simultaneously, rather than duplicating identical trie leaf chunks across
//!   the two.
//!
//! The following diagram show the XID\_Start and XID\_Continue Unicode boolean
//! properties in uncompressed form, in row-major order:
//!
//! <table>
//! <tr><th>XID_Start</th><th>XID_Continue</th></tr>
//! <tr>
//! <td><img alt="XID_Start bitmap" width="256" src="https://user-images.githubusercontent.com/1940490/168647353-c6eeb922-afec-49b2-9ef5-c03e9d1e0760.png"></td>
//! <td><img alt="XID_Continue bitmap" width="256" src="https://user-images.githubusercontent.com/1940490/168647367-f447cca7-2362-4d7d-8cd7-d21c011d329b.png"></td>
//! </tr>
//! </table>
//!
//! Uncompressed, these would take 140 K to store, which is beyond what would be
//! reasonable. However, as you can see there is a large degree of similarity
//! between the two bitmaps and across the rows, which lends well to
//! compression.
//!
//! This crate stores one 512-bit "row" of the above bitmaps in the leaf level
//! of a trie, and a single additional level to index into the leafs. There are
//! 137 unique 512-bit chunks across the two bitmaps.
//!
//! The chunk size of 512 bits is selected as the size that minimizes the total
//! size of the data structure. A smaller chunk, like 256 or 128 bits, would
//! achieve better deduplication but require a larger index. A larger chunk
//! would increase redundancy in the leaf bitmaps. 512 bit chunks are the
//! optimum for total size of the index plus leaf bitmaps.
//!
//! The chunk data is compressed using the Kuhn–Munkres algorithm for bipartite
//! matching to eliminate redundancies between the second half of any chunk and
//! the first half of any other chunk. This achieves an additional 8%
//! compression of the leaf level, leaving 126 chunks that can be indexed at the
//! half-chunk level. Note that this is not the same as using chunks which are
//! half the size, because it does not necessitate raising the size of the
//! trie's first level.
//!
//! Since an 8-bit half-chunk index can address only up to 128.5 chunks, in
//! order to keep this from capping how many chunks the leaf level is able to
//! hold, chunks are partitioned based on whether they are reachable from only
//! XID\_Start's index, both, or only XID\_Continue's index, and are arranged in
//! the trie's leaf level in this order. The two lookups perform indexing into
//! the leaf level relative to two different base addresses.
//!
//! In contrast to binary search or the `ucd-trie` crate, performing lookups in
//! this data structure is straight-line code with no need for branching.

#![no_std]
#![cfg_attr(
    not(verus_keep_ghost),
    allow(
        unused_features,
        reason = "feature gates shared with Verus attribute mode"
    )
)]
#![feature(proc_macro_hygiene)]
#![cfg_attr(not(verus_keep_ghost), feature(stmt_expr_attributes))]
#![doc(html_root_url = "https://docs.rs/unicode-ident/1.0.27")]
#![allow(
    clippy::doc_markdown,
    clippy::must_use_candidate,
    clippy::unreadable_literal
)]

#[rustfmt::skip]
mod tables;

#[cfg(verus_keep_ghost)]
#[path = "../specs/ranges.rs"]
mod ranges;
#[cfg(verus_keep_ghost)]
#[path = "../specs/ucd.rs"]
pub mod ucd;
#[cfg(verus_keep_ghost)]
pub use ranges::{in_xid_ranges, lemma_xid_range_bounds, lemma_xid_range_order, lemma_xid_ranges};

#[cfg(verus_keep_ghost)]
use crate::tables::{LEAF_DATA, TRIE_CONTINUE_DATA, TRIE_START_DATA};
use vstd::prelude::*;

pub use crate::tables::UNICODE_VERSION;
use crate::tables::{
    ASCII_CONTINUE, ASCII_START, CHUNK, LEAF, LEAF_CONTINUE, LEAF_START, TRIE_CONTINUE, TRIE_START,
    ZERO_CONTINUE, ZERO_START,
};

verus! {
#[verifier::memoize]
spec fn leaf_bytes() -> Seq<u8> { LEAF_DATA@ }

#[verifier::memoize]
spec fn trie_start_bytes() -> Seq<u8> { TRIE_START_DATA@ }

#[verifier::memoize]
spec fn trie_continue_bytes() -> Seq<u8> { TRIE_CONTINUE_DATA@ }

spec fn trie_bit(ch: char, trie: Seq<u8>, base: int) -> bool {
    trie_byte(ch as int / 8, trie, base) >> (ch as u32 % 8) & 1 != 0
}

spec fn trie_byte(byte: int, trie: Seq<u8>, base: int) -> u8 {
    let index = byte / (CHUNK as int);
    let chunk = if index < trie.len() { trie[index] } else { 0u8 };
    let offset = base + chunk as int * (CHUNK as int) / 2 + byte % (CHUNK as int);
    leaf_bytes()[offset]
}

pub closed spec fn spec_is_xid_start(ch: char) -> bool {
    if (ch as int) < 128 { ASCII_START & (1u128 << (ch as u128)) != 0 }
    else { trie_bit(ch, TRIE_START_DATA@, LEAF_START as int) }
}

pub closed spec fn spec_is_xid_continue(ch: char) -> bool {
    if (ch as int) < 128 { ASCII_CONTINUE & (1u128 << (ch as u128)) != 0 }
    else { trie_bit(ch, TRIE_CONTINUE_DATA@, LEAF_CONTINUE as int) }
}
}

/// Whether the character has the Unicode property XID\_Start.
#[verus_spec(returns spec_is_xid_start(ch))]
pub fn is_xid_start(ch: char) -> bool {
    if ch.is_ascii() {
        return ASCII_START & (1 << ch as u128) != 0;
    }
    let chunk = *TRIE_START
        .0
        .get(ch as usize / 8 / CHUNK)
        .unwrap_or(&TRIE_START.0[ZERO_START]);
    proof! { lemma_start_bounds(); }
    let offset = LEAF_START + chunk as usize * CHUNK / 2 + ch as usize / 8 % CHUNK;
    proof! { assert(offset < LEAF_DATA@.len()); }
    unsafe { LEAF.0.get_unchecked(offset) }.wrapping_shr(ch as u32 % 8) & 1 != 0
}

/// Whether the character has the Unicode property XID\_Continue.
#[verus_spec(returns spec_is_xid_continue(ch))]
pub fn is_xid_continue(ch: char) -> bool {
    if ch.is_ascii() {
        return ASCII_CONTINUE & (1 << ch as u128) != 0;
    }
    let chunk = *TRIE_CONTINUE
        .0
        .get(ch as usize / 8 / CHUNK)
        .unwrap_or(&TRIE_CONTINUE.0[ZERO_CONTINUE]);
    proof! { lemma_continue_bounds(); }
    let offset = LEAF_CONTINUE + chunk as usize * CHUNK / 2 + ch as usize / 8 % CHUNK;
    proof! { assert(offset < LEAF_DATA@.len()); }
    unsafe { LEAF.0.get_unchecked(offset) }.wrapping_shr(ch as u32 % 8) & 1 != 0
}

verus! {
spec fn checked(pred: spec_fn(int) -> bool, lo: int, hi: int) -> bool
    decreases hi - lo,
{
    if hi <= lo { true }
    else if hi == lo + 1 { pred(lo) }
    else {
        let mid = (lo + hi) / 2;
        checked(pred, lo, mid) && checked(pred, mid, hi)
    }
}

proof fn lemma_checked(pred: spec_fn(int) -> bool, lo: int, hi: int, i: int)
    requires lo <= i < hi, checked(pred, lo, hi),
    ensures pred(i),
    decreases hi - lo,
{
    if hi > lo + 1 {
        let mid = (lo + hi) / 2;
        if i < mid { lemma_checked(pred, lo, mid, i); }
        else { lemma_checked(pred, mid, hi, i); }
    }
}

spec fn start_byte(byte: int) -> u8 { trie_byte(byte, trie_start_bytes(), LEAF_START as int) }

spec fn continue_byte(byte: int) -> u8 { trie_byte(byte, trie_continue_bytes(), LEAF_CONTINUE as int) }

spec fn letter(code: int) -> bool { 65 <= code <= 90 || 97 <= code <= 122 }

spec fn ascii_agrees(code: int) -> bool {
    let start = ASCII_START & (1u128 << (code as u128)) != 0;
    let cont = ASCII_CONTINUE & (1u128 << (code as u128)) != 0;
    let shift = code as u32 % 8;
    &&& start == letter(code)
    &&& cont == (letter(code) || 48 <= code <= 57 || code == 95)
    &&& (start_byte(code / 8) >> shift & 1) == 0
    &&& (continue_byte(code / 8) >> shift & 1) == 0
}

pub proof fn lemma_ascii_xid(ch: char)
    requires (ch as int) < 128,
    ensures
        spec_is_xid_start(ch) == ('A' <= ch <= 'Z' || 'a' <= ch <= 'z'),
        spec_is_xid_continue(ch) == (spec_is_xid_start(ch) || '0' <= ch <= '9' || ch == '_'),
{
    lemma_ascii(ch);
}

proof fn lemma_ascii(ch: char)
    requires (ch as int) < 128,
    ensures spec_is_xid_start(ch) == ('A' <= ch <= 'Z' || 'a' <= ch <= 'z'),
        spec_is_xid_continue(ch) == ('A' <= ch <= 'Z' || 'a' <= ch <= 'z' || '0' <= ch <= '9' || ch == '_'),
        !trie_bit(ch, TRIE_START_DATA@, LEAF_START as int),
        !trie_bit(ch, TRIE_CONTINUE_DATA@, LEAF_CONTINUE as int),
{
    assert(checked(|i: int| ascii_agrees(i), 0, 128)) by {
        reveal(LEAF_DATA);
        reveal(TRIE_START_DATA);
        reveal(TRIE_CONTINUE_DATA);
        assert(checked(|i: int| ascii_agrees(i), 0, 128)) by (compute_only);
    }
    lemma_checked(|i: int| ascii_agrees(i), 0, 128, ch as int);
}

spec fn zero_bytes(i: int) -> bool {
    leaf_bytes()[LEAF_START as int + i] == 0 && leaf_bytes()[LEAF_CONTINUE as int + i] == 0
}

proof fn lemma_zero_bytes(i: int)
    requires 0 <= i < CHUNK,
    ensures zero_bytes(i),
{
    assert(checked(|i: int| zero_bytes(i), 0, 64)) by {
        reveal(LEAF_DATA);
        assert(checked(|i: int| zero_bytes(i), 0, 64)) by (compute_only);
    }
    lemma_checked(|i: int| zero_bytes(i), 0, 64, i);
}

proof fn lemma_tail(ch: char)
    ensures ch as int / 8 / 64 >= TRIE_START_DATA@.len() ==> !spec_is_xid_start(ch),
        ch as int / 8 / 64 >= TRIE_CONTINUE_DATA@.len() ==> !spec_is_xid_continue(ch),
{
    lemma_zero_bytes(ch as int / 8 % 64);
    let shift = ch as u32 % 8;
    assert((0u8 >> shift) & 1 == 0) by (bit_vector);
    let byte = ch as int / 8;
    assert(TRIE_START_DATA@.len() == 511 && TRIE_CONTINUE_DATA@.len() == 1793);
    if byte / 64 >= 511 { assert(start_byte(byte) == 0); }
    if byte / 64 >= 1793 { assert(continue_byte(byte) == 0); }
}

spec fn lane_included(start: int, cont: int, lane: int) -> bool {
    leaf_bytes()[start + lane] & !leaf_bytes()[cont + lane] == 0
}

#[verifier::memoize]
spec fn window_included(start: int, cont: int) -> bool {
    checked(|lane: int| lane_included(start, cont, lane), 0, 64)
}

spec fn chunk_included(index: int) -> bool {
    window_included(LEAF_START as int + trie_start_bytes()[index] as int * 32,
        LEAF_CONTINUE as int + trie_continue_bytes()[index] as int * 32)
}

pub proof fn lemma_start_implies_continue(ch: char)
    ensures spec_is_xid_start(ch) ==> spec_is_xid_continue(ch),
{
    let byte = ch as int / 8;
    if (ch as int) < 128 {
        lemma_ascii(ch);
    } else if byte / 64 >= TRIE_START_DATA@.len() {
        lemma_tail(ch);
    } else {
        assert(checked(|i: int| chunk_included(i), 0, 511)) by {
            reveal(LEAF_DATA);
            reveal(TRIE_START_DATA);
            reveal(TRIE_CONTINUE_DATA);
            assert(checked(|i: int| chunk_included(i), 0, 511)) by (compute_only);
        }
        lemma_checked(|i: int| chunk_included(i), 0, 511, byte / 64);
        let start_base = LEAF_START as int + trie_start_bytes()[byte / 64] as int * 32;
        let cont_base = LEAF_CONTINUE as int + trie_continue_bytes()[byte / 64] as int * 32;
        lemma_checked(|lane: int| lane_included(start_base, cont_base, lane), 0, 64, byte % 64);
        let start = start_byte(byte);
        let cont = continue_byte(byte);
        let shift = ch as u32 % 8;
        assert(start & !cont == 0 ==> (start >> shift) & 1 != 0 ==> (cont >> shift) & 1 != 0) by (bit_vector);
    }
}

proof fn lemma_start_bounds()
    ensures ZERO_START < TRIE_START_DATA@.len(),
        TRIE_START_DATA@[ZERO_START as int] == 0,
        forall|i: int| 0 <= i < TRIE_START_DATA@.len() ==>
            LEAF_START as int + (#[trigger] TRIE_START_DATA@[i]) as int * (CHUNK as int / 2) + CHUNK <= LEAF_DATA@.len(),
        forall|i: int| 0 <= i < 511 ==> #[trigger] TRIE_START_DATA@[i] <= 250,
{
    assert(TRIE_START_DATA@[ZERO_START as int] == 0) by {
        reveal(TRIE_START_DATA);
        assert(TRIE_START_DATA@[ZERO_START as int] == 0) by (compute_only);
    }
    assert(checked(|j: int| TRIE_START_DATA@[j] <= 250, 0, 511)) by {
        reveal(TRIE_START_DATA);
        assert(checked(|j: int| TRIE_START_DATA@[j] <= 250, 0, 511)) by (compute_only);
    }
    assert forall|i: int| 0 <= i < 511 implies #[trigger] TRIE_START_DATA@[i] <= 250 by {
        lemma_checked(|j: int| TRIE_START_DATA@[j] <= 250, 0, 511, i);
    }
}

proof fn lemma_continue_bounds()
    ensures ZERO_CONTINUE < TRIE_CONTINUE_DATA@.len(),
        TRIE_CONTINUE_DATA@[ZERO_CONTINUE as int] == 0,
        forall|i: int| 0 <= i < TRIE_CONTINUE_DATA@.len() ==>
            LEAF_CONTINUE as int + (#[trigger] TRIE_CONTINUE_DATA@[i]) as int * (CHUNK as int / 2) + CHUNK <= LEAF_DATA@.len(),
        forall|i: int| 0 <= i < 1793 ==> #[trigger] TRIE_CONTINUE_DATA@[i] <= 154,
{
    assert(TRIE_CONTINUE_DATA@[ZERO_CONTINUE as int] == 0) by {
        reveal(TRIE_CONTINUE_DATA);
        assert(TRIE_CONTINUE_DATA@[ZERO_CONTINUE as int] == 0) by (compute_only);
    }
    assert(checked(|j: int| TRIE_CONTINUE_DATA@[j] <= 154, 0, 1793)) by {
        reveal(TRIE_CONTINUE_DATA);
        assert(checked(|j: int| TRIE_CONTINUE_DATA@[j] <= 154, 0, 1793)) by (compute_only);
    }
    assert forall|i: int| 0 <= i < 1793 implies #[trigger] TRIE_CONTINUE_DATA@[i] <= 154 by {
        lemma_checked(|j: int| TRIE_CONTINUE_DATA@[j] <= 154, 0, 1793, i);
    }
}
}
