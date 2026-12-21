#[path = "../specs/ucd.rs"]
mod ucd;

use std::{env, fs};

fn main() {
    let path = env::args_os()
        .nth(1)
        .expect("expected DerivedCoreProperties.txt");
    let data = fs::read_to_string(path).unwrap();
    assert_eq!(
        data.lines().next(),
        Some("# DerivedCoreProperties-18.0.0.txt")
    );

    for (property, ranges) in [
        ("XID_Start", ucd::XID_START.as_slice()),
        ("XID_Continue", ucd::XID_CONTINUE.as_slice()),
    ] {
        let mut reference = ranges.iter().flat_map(|&(lo, hi)| lo..=hi);
        for line in data.lines() {
            let record = line.split('#').next().unwrap().trim();
            if record.is_empty() {
                continue;
            }
            let (codes, name) = record.split_once(';').unwrap();
            if name.trim() != property {
                continue;
            }
            let codes = codes.trim();
            let (lo, hi) = codes.split_once("..").unwrap_or((codes, codes));
            let hex = |s| u32::from_str_radix(s, 16).unwrap();
            for code in hex(lo)..=hex(hi) {
                assert_eq!(reference.next(), Some(code), "{property} at U+{code:04X}");
            }
        }
        assert_eq!(reference.next(), None, "extra code points in {property}");
    }
}
