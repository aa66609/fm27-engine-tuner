use super::*;
use crate::match_cache::layout::ExtendedLayoutVersion;
use image::Reader;

const ARM: [u8; 8] = [0x00, 0xbc, 0x47, 0x39, 0xc0, 0x03, 0x5f, 0xd6];
const INTEL: [u8; 12] = [
    0x55, 0x48, 0x89, 0xe5, 0x8a, 0x87, 0xef, 1, 0, 0, 0x5d, 0xc3,
];

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

const SLIDE: usize = 0x1234_0000;

fn synthetic_bytes(cpu: u32, getter: usize, code: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x3000];
    put32(&mut bytes, 0, 0xfeed_facf);
    put32(&mut bytes, 4, cpu);
    put32(&mut bytes, 16, 2);
    put32(&mut bytes, 20, 232 + 72);
    let text = &mut bytes[32..264];
    put32(text, 0, 0x19);
    put32(text, 4, 232);
    text[8..14].copy_from_slice(b"__TEXT");
    put(text, 32, 0x1000);
    put32(text, 60, 5);
    put32(text, 64, 2);
    text[72..78].copy_from_slice(b"__text");
    text[88..94].copy_from_slice(b"__TEXT");
    put(text, 104, 0x200);
    put(text, 112, 0x600);
    text[152..159].copy_from_slice(b"__const");
    text[168..174].copy_from_slice(b"__TEXT");
    put(text, 184, 0x800);
    put(text, 192, 0x800);
    let data = &mut bytes[264..336];
    put32(data, 0, 0x19);
    put32(data, 4, 72);
    data[8..20].copy_from_slice(b"__DATA_CONST");
    put(data, 24, 0x1000);
    put(data, 32, 0x2000);
    put32(data, 60, 3);
    bytes[0x300..0x300 + code.len()].copy_from_slice(code);
    for (i, name) in NAMES.iter().enumerate() {
        let pos = 0x800 + i * 0x80;
        bytes[pos..pos + name.len()].copy_from_slice(name);
        let ti = 0x1000 + i * 0x20;
        put(&mut bytes, ti + 8, SLIDE + pos);
        let vt = 0x1800 + i * 0x100;
        put(&mut bytes, vt - 8, SLIDE + ti);
        for index in 0..22 {
            put(&mut bytes, vt + 8 * index, SLIDE + 0x400 + index * 4);
        }
        if i == BASE {
            for decoy in [0x1400, 0x1500] {
                bytes.copy_within(vt - 8..vt + 32, decoy - 8);
                put(&mut bytes, decoy - 16, (-8isize) as usize);
            }
        }
    }
    put(&mut bytes, 0x1810, SLIDE + getter);
    bytes
}

fn scan(bytes: Vec<u8>) -> Option<MacosImage> {
    let header = bytes.get(..336)?.to_vec();
    let image = Image::parse(&header, SLIDE, SLIDE as isize, Reader::Mapped(bytes))?;
    MacosImage::scan(image).ok()
}

fn synthetic(cpu: u32, getter: usize, code: &[u8]) -> MacosImage {
    scan(synthetic_bytes(cpu, getter, code)).unwrap()
}

#[test]
fn macos_extended_layout_requires_only_the_verified_build_in_text_const() {
    use ExtendedLayoutVersion::{Fm27_2_0, Fm27_2_1, Unsupported};

    let cases: [(&[u8], ExtendedLayoutVersion); 6] = [
        (b"27.2.0+2531741\0", Fm27_2_0),
        (b"27.2.1+2536568\0", Fm27_2_1),
        (b"27.2.0+2531741\x0027.2.1+2536568\0", Unsupported),
        (b"27.2.2+2540000\0", Unsupported),
        (b"FM27\0", Unsupported),
        (b"", Unsupported),
    ];
    for (signature, expected) in cases {
        let mut bytes = synthetic_bytes(ARM64, 0x300, &ARM);
        bytes[0xb00..0xb00 + signature.len()].copy_from_slice(signature);
        let img = scan(bytes).unwrap();
        assert_eq!(probe_macos_extended_layout(&img).version, expected);
    }
}

#[test]
fn macos_extended_layout_rejects_conflicting_or_unreadable_later_ranges() {
    let mut bytes = synthetic_bytes(ARM64, 0x300, &ARM);
    bytes[0xb00..0xb07].copy_from_slice(b"27.2.1+");
    bytes[0xc00..0xc07].copy_from_slice(b"27.2.0+");
    let mut img = scan(bytes).unwrap();
    for later in [SLIDE + 0xc00, SLIDE + 0x3000] {
        img.image.names = vec![SLIDE + 0xb00..SLIDE + 0xb07, later..later + 7];
        assert_eq!(
            probe_macos_extended_layout(&img).version,
            ExtendedLayoutVersion::Unsupported
        );
    }
}

#[test]
fn macos_cstring_and_sectionless_fallback() {
    let mut bytes = synthetic_bytes(ARM64, 0x300, &ARM);
    bytes[184..193].copy_from_slice(b"__cstring");
    assert_eq!(
        scan(bytes.clone())
            .unwrap()
            .builder()
            .unwrap()
            .vtable1_flag_offset,
        Some(0x1ef)
    );
    put32(&mut bytes, 20, 144);
    put32(&mut bytes, 36, 72);
    put32(&mut bytes, 96, 0);
    bytes.copy_within(264..336, 104);
    assert_eq!(
        scan(bytes).unwrap().builder().unwrap().vtable1_flag_offset,
        Some(0x1ef)
    );
}

#[test]
fn macos_rejects_bad_sections_ambiguous_primary_and_non_code_targets() {
    let bytes = synthetic_bytes(ARM64, 0x300, &ARM);
    for (field, invalid) in [(36, 0), (96, 3), (224, 0x1001)] {
        let mut corrupt = bytes.clone();
        put32(&mut corrupt, field, invalid);
        assert!(scan(corrupt).is_none());
    }
    let mut ambiguous = bytes.clone();
    put(&mut ambiguous, 0x1400 - 16, 0);
    assert!(locate_base_playing_data_vtables_macos(&scan(ambiguous).unwrap()).is_err());
    for target in [0x401, 0x800, 0x1200, 0x4000] {
        let mut corrupt = bytes.clone();
        put(&mut corrupt, 0x1800 + 21 * 8, SLIDE + target);
        assert!(scan(corrupt).unwrap().builder().is_err());
    }
}

#[test]
fn macos_slid_text_const_and_primary_vtables() {
    for (cpu, code) in [(ARM64, ARM.as_slice()), (X86_64, INTEL.as_slice())] {
        let img = synthetic(cpu, 0x300, code);
        let b = img.builder().unwrap();
        assert_eq!(b.vtable1_flag_offset, Some(0x1ef));
        assert_eq!(b.vtable1_fn_rva, Some(0x300));
        assert_eq!(b.vtable20_slot_addr, SLIDE + 0x1800 + 21 * 8);
        assert_eq!(
            locate_pressing_vtable_macos(&img).unwrap().slot_addr,
            SLIDE + 0x1910
        );
        assert_eq!(
            locate_commentary_vtable_macos(&img).unwrap().slot_addr,
            SLIDE + 0x1a28
        );
        assert_eq!(
            locate_match_playing_data_vtables_macos(&img)
                .unwrap()
                .vt1_slot_addr,
            SLIDE + 0x1b10
        );
        let base = locate_base_playing_data_vtables_macos(&img).unwrap();
        assert_eq!(base.vtable_addr, SLIDE + 0x1c00);
        assert_eq!(base.vt2_slot_addr, SLIDE + 0x1c18);
    }
}

#[test]
fn macos_watched_getter_shapes_fail_closed() {
    assert_eq!(
        watched_offset(X86_64, &[0x8a, 0x87, 0xef, 1, 0, 0, 0xc3]),
        Some(0x1ef)
    );
    assert_eq!(
        watched_offset(X86_64, &[0xf, 0xb6, 0x87, 0xef, 1, 0, 0, 0xc3]),
        Some(0x1ef)
    );
    assert_eq!(
        watched_offset(X86_64, &[0x8a, 0x87, 0, 0, 0, 0, 0xc3]),
        None
    );
    assert_eq!(
        watched_offset(X86_64, &[0x8a, 0x87, 0, 0, 1, 0, 0xc3]),
        None
    );
    assert_eq!(
        watched_offset(ARM64, &[0, 0, 0x40, 0x39, 0xc0, 3, 0x5f, 0xd6]),
        None
    );
    for (cpu, code) in [(ARM64, ARM.as_slice()), (X86_64, INTEL.as_slice())] {
        let mut invalid = code.to_vec();
        invalid[0] ^= 1;
        let b = synthetic(cpu, 0x300, &invalid).builder().unwrap();
        assert!(b.vtable1_fn_addr.is_none() && b.vtable1_external_hook.is_none());
        assert_eq!(watched_offset(cpu, &code[..code.len() - 1]), None);
        let ext = synthetic(cpu, 0x4000, code).builder().unwrap();
        assert!(ext.vtable1_fn_addr.is_none());
        assert!(ext.vtable1_external_hook.unwrap().contains("0x12344000"));
        assert!(
            synthetic(cpu, 0x800, code)
                .builder()
                .unwrap()
                .vtable1_fn_addr
                .is_none()
        );
    }
}

#[test]
fn macos_universal_game_plugin_27_2_0() {
    let Some(file) = std::env::var_os("FM27_MACOS_GAME_PLUGIN") else {
        eprintln!("FM27_MACOS_GAME_PLUGIN not supplied; skipping Universal binary check");
        return;
    };
    let fat = std::fs::read(file).unwrap();
    let mut previous_version = None;
    for (cpu, expected_27_2_0, expected_27_2_1) in [
        (
            ARM64,
            [
                0x05735000, 0x02ebe31c, 0x02ed1e70, 0x057dab80, 0x0490996c, 0x057dbdb8, 0x049cd1bc,
                0x057da080, 0x04502ee8, 0x04503078, 0x057dd9f8, 0x04ab9d14, 0x04aba03c,
            ],
            [
                0x05735000, 0x02ebe320, 0x02ed1e74, 0x057dab80, 0x04909760, 0x057dbdb8, 0x049cd0d4,
                0x057da080, 0x04502eec, 0x0450307c, 0x057dd9f8, 0x04ab9c2c, 0x04ab9f54,
            ],
        ),
        (
            X86_64,
            [
                0x05ce53f8, 0x031edc50, 0x03207560, 0x05d8aa80, 0x04e475f0, 0x05d8bcb8, 0x04f46730,
                0x05d89ef0, 0x04a1b020, 0x04a1b180, 0x05d8d8f8, 0x0505ccb0, 0x0505d000,
            ],
            [
                0x05ce53f8, 0x031edc50, 0x03207560, 0x05d8aa80, 0x04e47310, 0x05d8bcb8, 0x04f46710,
                0x05d89ef0, 0x04a1b020, 0x04a1b180, 0x05d8d8f8, 0x0505cc90, 0x0505cfe0,
            ],
        ),
    ] {
        let img = offline::load(offline::slice(&fat, cpu));
        let version = probe_macos_extended_layout(&img).version;
        let expected = match version {
            ExtendedLayoutVersion::Fm27_2_0 => expected_27_2_0,
            ExtendedLayoutVersion::Fm27_2_1 => expected_27_2_1,
            ExtendedLayoutVersion::Unsupported => panic!("unsupported FM27 build on CPU {cpu:#x}"),
        };
        if let Some(previous) = previous_version.replace(version) {
            assert_eq!(version, previous, "Universal slices disagree on FM27 version");
        }
        let b = img.builder().unwrap();
        let p = locate_pressing_vtable_macos(&img).unwrap();
        let c = locate_commentary_vtable_macos(&img).unwrap();
        let m = locate_match_playing_data_vtables_macos(&img).unwrap();
        let base = locate_base_playing_data_vtables_macos(&img).unwrap();
        assert_eq!(b.vtable1_flag_offset, Some(0x1ef));
        assert_eq!(b.vtable20_slot_addr, b.vtable_addr + 21 * 8);
        assert_eq!(p.slot_addr, p.vtable_addr + 2 * 8);
        assert_eq!(c.slot_addr, c.vtable_addr + 5 * 8);
        for role in [m, base] {
            assert_eq!(role.vt1_slot_addr, role.vtable_addr + 2 * 8);
            assert_eq!(role.vt2_slot_addr, role.vtable_addr + 3 * 8);
        }
        let actual = [
            b.vtable_addr,
            b.vtable1_fn_addr.unwrap(),
            b.orig_fn_addr,
            p.vtable_addr,
            p.orig_fn_addr,
            c.vtable_addr,
            c.orig_fn_addr,
            m.vtable_addr,
            m.vt1_fn_addr,
            m.vt2_fn_addr,
            base.vtable_addr,
            base.vt1_fn_addr,
            base.vt2_fn_addr,
        ];
        assert_eq!(actual, expected, "CPU {cpu:#x}: {actual:#x?}");
        eprintln!("CPU {cpu:#x}: 5 primary vtables, 7 slots and watched getter +0x1ef verified");
    }
}
