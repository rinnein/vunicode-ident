use vstd::prelude::*;

use super::*;
use crate::ucd::{xid_continue, xid_start};

verus! {

pub open spec fn in_xid_ranges(ch: char, ranges: Seq<(u32, u32)>) -> bool {
    exists|i: int| 0 <= i < ranges.len() && (#[trigger] ranges[i]).0 <= (ch as int) <= ranges[i].1
}

pub proof fn lemma_xid_ranges(ch: char)
    ensures
        spec_is_xid_start(ch) == in_xid_ranges(ch, xid_start()),
        spec_is_xid_continue(ch) == in_xid_ranges(ch, xid_continue()),
{
    assert(entries_agree(true)) by {
        reveal(xid_start);
        reveal(TRIE_START_DATA);
        reveal(LEAF_DATA);
        assert(entries_agree(true)) by (compute_only);
    }
    assert(entries_agree(false)) by {
        reveal(xid_continue);
        reveal(TRIE_CONTINUE_DATA);
        reveal(LEAF_DATA);
        assert(entries_agree(false)) by (compute_only);
    }
    lemma_membership(ch, true);
    lemma_membership(ch, false);
}

pub proof fn lemma_xid_range_bounds(ranges: Seq<(u32, u32)>, i: int)
    requires
        ranges == xid_start() || ranges == xid_continue(),
        0 <= i < ranges.len(),
    ensures
        ranges[i].0 <= ranges[i].1 <= 0x10ffff,
        ranges[i].1 < 0xd800 || 0xe000 <= ranges[i].0,
        i + 1 < ranges.len() ==> ranges[i].1 as int + 1 < ranges[i + 1].0,
{
    assert(well_formed(true)) by {
        reveal(xid_start);
        assert(well_formed(true)) by (compute_only);
    }
    assert(well_formed(false)) by {
        reveal(xid_continue);
        assert(well_formed(false)) by (compute_only);
    }
    let start = ranges == xid_start();
    lemma_checked(|j: int| valid_entry(start, j), 0, ranges.len() as int, i);
}

pub proof fn lemma_xid_range_order(ranges: Seq<(u32, u32)>, i: int, j: int)
    requires
        ranges == xid_start() || ranges == xid_continue(),
        0 <= i < j < ranges.len(),
    ensures ranges[i].1 as int + 1 < ranges[j].0,
    decreases j - i,
{
    lemma_xid_range_bounds(ranges, i);
    if i + 1 < j {
        lemma_xid_range_bounds(ranges, i + 1);
        lemma_xid_range_order(ranges, i + 1, j);
    }
}

spec fn valid_entry(start: bool, i: int) -> bool {
    let ranges = xid_ranges(start);
    let (lo, hi) = ranges[i];
    &&& lo <= hi <= 0x10ffff
    &&& (hi < 0xd800 || 0xe000 <= lo)
    &&& (i + 1 >= ranges.len() || hi as int + 1 < ranges[i + 1].0)
}

spec fn well_formed(start: bool) -> bool {
    checked(|i: int| valid_entry(start, i), 0, xid_ranges(start).len() as int)
}

#[verifier::memoize]
spec fn xid_ranges(start: bool) -> Seq<(u32, u32)> {
    if start { xid_start() } else { xid_continue() }
}

spec fn entries_agree(start: bool) -> bool {
    checked(|i: int| entry(start, i), 0, xid_ranges(start).len() as int + 1)
}

spec fn accepts(ch: char, start: bool) -> bool {
    if start { spec_is_xid_start(ch) } else { spec_is_xid_continue(ch) }
}

spec fn ascii_bit(start: bool, code: int) -> bool {
    let mask = if start { ASCII_START } else { ASCII_CONTINUE };
    mask & (1u128 << (code as u128)) != 0
}

spec fn block_offset(start: bool, block: int) -> int {
    let trie = if start { trie_start_bytes() } else { trie_continue_bytes() };
    let base = if start { LEAF_START } else { LEAF_CONTINUE };
    let chunk = if block < trie.len() { trie[block] } else { 0u8 };
    base as int + chunk as int * 32
}

spec fn leaf_bit(offset: int, bit: int) -> bool {
    leaf_bytes()[offset + bit / 8] >> ((bit % 8) as u32) & 1 != 0
}

#[verifier::memoize]
spec fn window(offset: int, lo: int, hi: int, value: bool) -> bool {
    checked(|bit: int| leaf_bit(offset, bit) == value, lo, hi)
}

spec fn block_agrees(start: bool, block: int, lo: int, hi: int, value: bool) -> bool {
    let first = if lo > block * 512 { lo - block * 512 } else { 0 };
    let last = if hi < block * 512 + 512 { hi - block * 512 } else { 512 };
    window(block_offset(start, block), first, last, value)
}

spec fn span(start: bool, lo: int, hi: int, value: bool) -> bool {
    let first = if lo < 128 { 128 } else { lo };
    let last = if hi > 128 { 128 } else { hi };
    &&& checked(|code: int| ascii_bit(start, code) == value, lo, last)
    &&& checked(|b: int| block_agrees(start, b, first, hi, value), first / 512, (hi + 511) / 512)
}

spec fn gap_start(start: bool, i: int) -> int {
    if i == 0 { 0 } else { xid_ranges(start)[i - 1].1 as int + 1 }
}

spec fn entry(start: bool, i: int) -> bool {
    let ranges = xid_ranges(start);
    if i == ranges.len() {
        span(start, gap_start(start, i), 0x110000, false)
    } else {
        &&& span(start, gap_start(start, i), ranges[i].0 as int, false)
        &&& span(start, ranges[i].0 as int, ranges[i].1 as int + 1, true)
    }
}

proof fn lemma_span(ch: char, start: bool, lo: int, hi: int, value: bool)
    requires lo <= (ch as int) < hi, span(start, lo, hi, value),
    ensures accepts(ch, start) == value,
{
    let code = ch as int;
    if code < 128 {
        let last = if hi > 128 { 128 } else { hi };
        lemma_checked(|c: int| ascii_bit(start, c) == value, lo, last, code);
    } else {
        let first = if lo < 128 { 128 } else { lo };
        let block = code / 512;
        let bit = code % 512;
        lemma_checked(|b: int| block_agrees(start, b, first, hi, value), first / 512, (hi + 511) / 512, block);
        let left = if first > block * 512 { first - block * 512 } else { 0 };
        let right = if hi < block * 512 + 512 { hi - block * 512 } else { 512 };
        let offset = block_offset(start, block);
        lemma_checked(|k: int| leaf_bit(offset, k) == value, left, right, bit);
        assert(code / 8 / 64 == block);
        assert(code / 8 % 64 == bit / 8);
        assert(ch as u32 % 8 == (bit % 8) as u32);
    }
}

proof fn lemma_gap(ch: char, start: bool, i: int)
    requires
        entries_agree(start),
        !in_xid_ranges(ch, xid_ranges(start)),
        0 <= i <= xid_ranges(start).len(),
        i == xid_ranges(start).len() || (ch as int) < xid_ranges(start)[i].0,
    ensures !accepts(ch, start),
    decreases i,
{
    let ranges = xid_ranges(start);
    let lo = gap_start(start, i);
    if (ch as int) < lo {
        assert(i > 0);
        assert((ch as int) < ranges[i - 1].0);
        lemma_gap(ch, start, i - 1);
    } else {
        lemma_checked(|j: int| entry(start, j), 0, ranges.len() as int + 1, i);
        let hi = if i == ranges.len() { 0x110000 } else { ranges[i].0 as int };
        lemma_span(ch, start, lo, hi, false);
    }
}

proof fn lemma_membership(ch: char, start: bool)
    requires entries_agree(start),
    ensures accepts(ch, start) == in_xid_ranges(ch, xid_ranges(start)),
{
    let ranges = xid_ranges(start);
    if in_xid_ranges(ch, ranges) {
        let i = choose|i: int| 0 <= i < ranges.len() && (#[trigger] ranges[i]).0 <= (ch as int) <= ranges[i].1;
        lemma_checked(|j: int| entry(start, j), 0, ranges.len() as int + 1, i);
        lemma_span(ch, start, ranges[i].0 as int, ranges[i].1 as int + 1, true);
    } else {
        lemma_gap(ch, start, ranges.len() as int);
    }
}

}
