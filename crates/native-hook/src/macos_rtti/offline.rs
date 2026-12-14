use super::MacosImage;
use super::image::{Image, Reader, SEGMENT_64, commands, u32_at, word};

const CHAINED_FIXUPS: u32 = 0x8000_0034;
const PTR_64: u16 = 2;
const PTR_64_OFFSET: u16 = 6;

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn short(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

pub(super) fn slice(fat: &[u8], cpu: u32) -> &[u8] {
    assert_eq!(be32(fat, 0), 0xcafe_babe);
    let count = be32(fat, 4) as usize;
    let arch = fat[8..8 + 20 * count]
        .chunks_exact(20)
        .find(|a| be32(a, 0) == cpu)
        .unwrap();
    let start = be32(arch, 8) as usize;
    let thin = &fat[start..start + be32(arch, 12) as usize];
    assert_eq!(u32_at(thin, 4), Some(cpu));
    thin
}

/// Resolve rebases in a private VM-layout copy. Imports have no offline address.
fn chain(page: &mut [u8], mut at: usize, format: u16, base: usize) -> usize {
    let mut rebases = 0;
    loop {
        let raw = word(page, at).unwrap();
        rebases += usize::from(raw >> 63 == 0);
        let target = raw & ((1usize << 36) - 1);
        let high = ((raw >> 36) & 0xff) << 56;
        let value = if raw >> 63 != 0 {
            0
        } else if format == PTR_64_OFFSET {
            base.checked_add(target).unwrap() | high
        } else {
            target | high
        };
        page[at..at + 8].copy_from_slice(&value.to_le_bytes());
        let next = (raw >> 51) & 0xfff;
        if next == 0 {
            break;
        }
        at += next * 4;
    }
    rebases
}

fn segment_chains(mapped: &mut [u8], info: &[u8], base: usize) -> usize {
    let mut rebases = 0;
    let page_size = short(info, 4) as usize;
    let format = short(info, 6);
    assert!(matches!(format, PTR_64 | PTR_64_OFFSET));
    let seg = word(info, 8).unwrap();
    for i in 0..short(info, 20) as usize {
        let start = short(info, 22 + i * 2);
        if start == 0xffff {
            continue;
        }
        let offset = seg + i * page_size;
        let page = &mut mapped[offset..offset + page_size];
        if start & 0x8000 == 0 {
            rebases += chain(page, start as usize, format, base);
        } else {
            let mut index = (start & 0x7fff) as usize;
            loop {
                let entry = short(info, 22 + index * 2);
                rebases += chain(page, (entry & 0x7fff) as usize, format, base);
                if entry & 0x8000 != 0 {
                    break;
                }
                index += 1;
            }
        }
    }
    rebases
}

fn apply_fixups(mapped: &mut [u8], fixups: &[u8], base: usize) -> usize {
    let mut rebases = 0;
    assert_eq!(u32_at(fixups, 0), Some(0));
    let starts = &fixups[u32_at(fixups, 4).unwrap() as usize..];
    for i in 0..u32_at(starts, 0).unwrap() as usize {
        let offset = u32_at(starts, 4 + i * 4).unwrap() as usize;
        if offset != 0 {
            let len = u32_at(starts, offset).unwrap() as usize;
            rebases += segment_chains(mapped, &starts[offset..offset + len], base);
        }
    }
    rebases
}

pub(super) fn load(thin: &[u8]) -> MacosImage {
    let cmds = commands(thin).expect("load commands");
    let segments: Vec<_> = cmds
        .iter()
        .copied()
        .filter(|s| u32_at(s, 0) == Some(SEGMENT_64))
        .collect();
    let text = segments.iter().find(|s| &s[8..15] == b"__TEXT\0").unwrap();
    let base = word(text, 24).unwrap();
    let end = segments
        .iter()
        .map(|s| word(s, 24).unwrap() + word(s, 32).unwrap())
        .max()
        .unwrap();
    assert!(end - base <= 512 * 1024 * 1024);
    let mut mapped = vec![0; end - base];
    for seg in segments {
        let size = word(seg, 48).unwrap();
        if size == 0 {
            continue;
        }
        let dest = word(seg, 24).unwrap() - base;
        let src = word(seg, 40).unwrap();
        assert!(size <= word(seg, 32).unwrap());
        mapped[dest..dest + size].copy_from_slice(&thin[src..src + size]);
    }
    let fix = cmds
        .iter()
        .find(|s| u32_at(s, 0) == Some(CHAINED_FIXUPS))
        .expect("LC_DYLD_CHAINED_FIXUPS");
    let offset = u32_at(fix, 8).unwrap() as usize;
    let len = u32_at(fix, 12).unwrap() as usize;
    let rebases = apply_fixups(&mut mapped, &thin[offset..offset + len], base);
    let expected = match u32_at(thin, 4) {
        Some(super::ARM64) => 193_790,
        Some(super::X86_64) => 192_711,
        _ => panic!("unexpected CPU"),
    };
    assert_eq!(rebases, expected, "FM27 27.2.0 chained rebase count");
    let image = Image::parse(thin, base, 0, Reader::Mapped(mapped)).expect("Mach-O layout");
    MacosImage::scan(image).expect("Itanium RTTI")
}

#[test]
fn macos_rebases_both_formats_and_skips_imports() {
    for format in [PTR_64, PTR_64_OFFSET] {
        let mut page = [0; 24];
        page[..8].copy_from_slice(&(0xabcdu64 | 2 << 51).to_le_bytes());
        page[8..16].copy_from_slice(&(1u64 << 63 | 2 << 51).to_le_bytes());
        page[16..].copy_from_slice(&0x1234u64.to_le_bytes());
        assert_eq!(chain(&mut page, 0, format, 0x100000), 2);
        let base = if format == PTR_64 { 0 } else { 0x100000 };
        assert_eq!(word(&page, 0), Some(base + 0xabcd));
        assert_eq!(word(&page, 8), Some(0));
        assert_eq!(word(&page, 16), Some(base + 0x1234));
    }
}
