use super::{
    MAX_EXPORT_NAMES, MAX_NAME_LEN, hook_export_names, macho, macho_export_names, synthetic_pe,
};

const EXPORTS: [&str; 5] = [
    "fm27_hook_start",
    "fm27_hook_players_skipped_scope",
    "fm27_hook_star_players_gated",
    "fm27_hook_live_flair_boosts",
    "fm27_hook_hero_boosts",
];

fn put(img: &mut [u8], offset: usize, value: u32) {
    img[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn header(command: u32, size: usize) -> Vec<u8> {
    let mut img = vec![0; 32 + size];
    img[..4].copy_from_slice(&macho::THIN);
    put(&mut img, 4, 0x0100_000c);
    put(&mut img, 12, 6);
    put(&mut img, 16, 1);
    put(&mut img, 20, size as u32);
    put(&mut img, 32, command);
    put(&mut img, 36, size as u32);
    img
}

/// Creates an arm64 dylib with one externally defined nlist_64 per C symbol.
pub(crate) fn synthetic_macho(names: &[&str]) -> Vec<u8> {
    let mut img = header(2, 24);
    let strings = 56 + 16 * names.len();
    put(&mut img, 40, 56);
    put(&mut img, 44, names.len() as u32);
    put(&mut img, 48, strings as u32);
    img.resize(strings + 1, 0);
    for (i, name) in names.iter().enumerate() {
        let index = img.len() - strings;
        let entry = 56 + 16 * i;
        put(&mut img, entry, index as u32);
        img[entry + 4] = 0x0f;
        img[entry + 5] = 1;
        img.push(b'_');
        img.extend_from_slice(name.as_bytes());
        img.push(0);
    }
    let len = img.len() - strings;
    put(&mut img, 52, len as u32);
    img
}

fn stripped(command: u32, trie: &[u8]) -> Vec<u8> {
    let size = if command == 0x8000_0033 { 16 } else { 48 };
    let mut img = header(command, size);
    let offset = img.len();
    put(&mut img, offset - 8, offset as u32);
    put(&mut img, offset - 4, trie.len() as u32);
    img.extend_from_slice(trie);
    img
}

#[test]
fn detects_formats_and_filters_undefined_local_debug_and_private_symbols() {
    let mut img = synthetic_macho(&EXPORTS);
    assert_eq!(hook_export_names(&img).unwrap(), EXPORTS);
    assert_eq!(hook_export_names(&synthetic_pe(&EXPORTS)).unwrap(), EXPORTS);
    assert!(hook_export_names(b"unrecognized").is_err());
    for (i, kind) in [1, 0x0e, 0xef, 0x1f].into_iter().enumerate() {
        img[60 + i * 16] = kind;
    }
    assert_eq!(macho_export_names(&img).unwrap(), EXPORTS[4..]);
}

#[test]
fn empty_trie_edge_preserves_prefix_but_cannot_form_a_cycle() {
    let trie = b"\0\x01_name\0\x09\0\x01\0\x0d\x02\0\x01\0";
    assert_eq!(hook_export_names(&stripped(0x8000_0033, trie)).unwrap(), ["name"]);
    assert!(hook_export_names(&stripped(0x8000_0033, b"\0\x01\0\0")).is_err());
}

#[test]
fn universal_prefers_arm64_and_bounds_each_slice() {
    let mut img = vec![0; 48];
    img[..4].copy_from_slice(&macho::FAT);
    img[4..8].copy_from_slice(&2u32.to_be_bytes());
    for (i, (cpu, name)) in [(0x0100_0007u32, "x64"), (0x0100_000c, "arm64")]
        .into_iter()
        .enumerate()
    {
        let mut slice = synthetic_macho(&[name]);
        put(&mut slice, 4, cpu);
        let entry = 8 + 20 * i;
        let start = img.len() as u32;
        img[entry..entry + 4].copy_from_slice(&cpu.to_be_bytes());
        img[entry + 8..entry + 12].copy_from_slice(&start.to_be_bytes());
        img[entry + 12..entry + 16].copy_from_slice(&(slice.len() as u32).to_be_bytes());
        img.extend(slice);
    }
    assert_eq!(hook_export_names(&img).unwrap(), ["arm64"]);
    img.pop();
    assert_eq!(hook_export_names(&img).unwrap(), ["x64"]);
    assert!(hook_export_names(&img[..48]).is_err());
}

#[test]
fn reads_both_dyld_trie_commands_and_multibyte_offsets() {
    let mut trie = b"\0\x01_fm27_\0\x80\x01".to_vec();
    trie.resize(128, 0);
    trie.extend_from_slice(b"\0\x01hook_start\0\x8f\x01\x02\0\x01\0");
    for command in [0x8000_0033, 0x8000_0022] {
        let img = stripped(command, &trie);
        assert_eq!(hook_export_names(&img).unwrap(), ["fm27_hook_start"]);
    }
}

#[test]
fn empty_symtab_falls_back_to_trie_and_limits_traversal_depth() {
    let mut img = header(2, 40);
    put(&mut img, 16, 2);
    put(&mut img, 36, 24);
    put(&mut img, 56, 0x8000_0033);
    put(&mut img, 60, 16);
    put(&mut img, 64, 72);
    let trie = b"\0\x01_name\0\x09\x02\0\x01\0";
    put(&mut img, 68, trie.len() as u32);
    img.extend_from_slice(trie);
    assert_eq!(hook_export_names(&img).unwrap(), ["name"]);

    let mut chain = Vec::new();
    for _ in 0..64 {
        let mut child = chain.len() + 5;
        chain.extend_from_slice(b"\0\x01x\0");
        if child >= 128 {
            child += 1;
            chain.push((child as u8) | 0x80);
            child >>= 7;
        }
        chain.push(child as u8);
    }
    chain.extend_from_slice(b"\x02\0\x01\0");
    let err = hook_export_names(&stripped(0x8000_0033, &chain)).unwrap_err();
    assert!(err.contains("oversized"));
}

#[test]
fn rejects_truncated_or_malformed_macho() {
    let img = synthetic_macho(&EXPORTS);
    for len in 0..img.len() {
        assert!(hook_export_names(&img[..len]).is_err(), "length {len}");
    }
    for offset in [16, 20, 36, 40, 44, 48, 52, 56] {
        let mut bad = img.clone();
        put(&mut bad, offset, u32::MAX);
        assert!(hook_export_names(&bad).is_err(), "field {offset}");
    }
    let mut bad = img;
    *bad.last_mut().unwrap() = 1;
    assert!(hook_export_names(&bad).is_err());
    assert!(hook_export_names(&synthetic_macho(&[&"a".repeat(MAX_NAME_LEN)])).is_err());
    assert!(hook_export_names(&synthetic_macho(&vec!["x"; MAX_EXPORT_NAMES + 1])).is_err());
    for trie in [
        b"\0\x01x\0\0".as_slice(),
        &[0xff; 12],
        b"\0\x01x\0\x7f",
        b"\0\x01x\0\x05\x04",
    ] {
        assert!(hook_export_names(&stripped(0x8000_0033, trie)).is_err());
    }
}
