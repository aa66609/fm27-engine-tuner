mod macho;

#[cfg(test)]
mod macho_tests;
#[cfg(test)]
pub(crate) use macho_tests::synthetic_macho;

/// Reads hook capabilities without loading or executing the native library.
pub fn hook_export_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.starts_with(b"MZ") {
        pe_export_names(bytes)
    } else if bytes.starts_with(&macho::THIN) || bytes.starts_with(&macho::FAT) {
        macho_export_names(bytes)
    } else {
        Err("unrecognized native library format (neither PE nor Mach-O)".into())
    }
}

/// Returns unprefixed C exports from a thin or universal 64-bit Mach-O image.
pub fn macho_export_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    macho::exports(bytes)
}

/// Upper bound on export names read, far above the hook's handful; stops absurd counts early.
const MAX_EXPORT_NAMES: usize = 4096;
/// Upper bound on one export name's length in bytes.
const MAX_NAME_LEN: usize = 512;

fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let end = off.checked_add(2).ok_or("offset overflow")?;
    let s = b.get(off..end).ok_or_else(|| format!("truncated at {off:#x}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let end = off.checked_add(4).ok_or("offset overflow")?;
    let s = b.get(off..end).ok_or_else(|| format!("truncated at {off:#x}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b).ok_or_else(|| "offset overflow".to_string())
}

struct Section {
    va: u32,
    span: u32,
    raw_ptr: u32,
    raw_size: u32,
}

/// Maps an RVA to a file offset through the section table.
fn rva_to_offset(sections: &[Section], rva: u32) -> Result<usize, String> {
    for s in sections {
        let rel = rva.wrapping_sub(s.va);
        if rva >= s.va && rel < s.span {
            if rel >= s.raw_size {
                return Err(format!("RVA {rva:#x} has no file data"));
            }
            return add(s.raw_ptr as usize, rel as usize);
        }
    }
    Err(format!("RVA {rva:#x} is outside every section"))
}

/// Returns the exported symbol names of the PE image in `bytes` (empty when it has no export
/// table), or an error describing why the bytes are not a readable PE image.
pub fn pe_export_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.get(0..2) != Some(b"MZ".as_slice()) {
        return Err("missing MZ header".to_string());
    }
    let pe = read_u32(bytes, 0x3c)? as usize;
    if bytes.get(pe..add(pe, 4)?) != Some(b"PE\0\0".as_slice()) {
        return Err("missing PE signature".to_string());
    }
    let coff = add(pe, 4)?;
    let n_sections = read_u16(bytes, add(coff, 2)?)? as usize;
    let opt_size = read_u16(bytes, add(coff, 16)?)? as usize;
    let opt = add(coff, 20)?;
    // (offset of NumberOfRvaAndSizes, offset of the data directories) per optional-header magic.
    let (n_dirs_off, dirs_off) = match read_u16(bytes, opt)? {
        0x10b => (92, 96),
        0x20b => (108, 112),
        m => return Err(format!("unknown optional header magic {m:#x}")),
    };
    if opt_size < dirs_off + 8 || read_u32(bytes, add(opt, n_dirs_off)?)? == 0 {
        return Ok(Vec::new());
    }
    let export_rva = read_u32(bytes, add(opt, dirs_off)?)?;
    if export_rva == 0 {
        return Ok(Vec::new());
    }

    let sec_table = add(opt, opt_size)?;
    let mut sections = Vec::with_capacity(n_sections.min(96));
    for i in 0..n_sections.min(96) {
        let s = add(sec_table, i * 40)?;
        let vsize = read_u32(bytes, add(s, 8)?)?;
        let raw_size = read_u32(bytes, add(s, 16)?)?;
        sections.push(Section {
            va: read_u32(bytes, add(s, 12)?)?,
            span: vsize.max(raw_size),
            raw_ptr: read_u32(bytes, add(s, 20)?)?,
            raw_size,
        });
    }

    let dir = rva_to_offset(&sections, export_rva)?;
    let n_names = read_u32(bytes, add(dir, 24)?)? as usize;
    if n_names > MAX_EXPORT_NAMES {
        return Err(format!("implausible export name count {n_names}"));
    }
    let names_rva = read_u32(bytes, add(dir, 32)?)?;
    let mut names = Vec::with_capacity(n_names);
    for i in 0..n_names {
        let entry_rva = names_rva
            .checked_add((i as u32) * 4)
            .ok_or("export name table overflow")?;
        let name_rva = read_u32(bytes, rva_to_offset(&sections, entry_rva)?)?;
        let start = rva_to_offset(&sections, name_rva)?;
        let tail = bytes.get(start..).ok_or("export name out of range")?;
        let len = tail
            .iter()
            .take(MAX_NAME_LEN)
            .position(|&c| c == 0)
            .ok_or("unterminated export name")?;
        let name = std::str::from_utf8(&tail[..len]).map_err(|_| "export name is not UTF-8")?;
        names.push(name.to_string());
    }
    Ok(names)
}

/// Builds a tiny well-formed PE32+ DLL image exporting `names` (test fixture).
#[cfg(test)]
pub(crate) fn synthetic_pe(names: &[&str]) -> Vec<u8> {
    const SEC_RVA: u32 = 0x1000;
    const SEC_RAW: usize = 0x200;
    // Section payload: export directory (40 bytes), name pointer table, then the names.
    let mut sec = vec![0u8; 40];
    let names_tbl = sec.len();
    sec.resize(names_tbl + names.len() * 4, 0);
    let mut name_rvas = Vec::new();
    for n in names {
        name_rvas.push(SEC_RVA + sec.len() as u32);
        sec.extend_from_slice(n.as_bytes());
        sec.push(0);
    }
    for (i, rva) in name_rvas.iter().enumerate() {
        sec[names_tbl + i * 4..names_tbl + i * 4 + 4].copy_from_slice(&rva.to_le_bytes());
    }
    sec[24..28].copy_from_slice(&(names.len() as u32).to_le_bytes());
    sec[32..36].copy_from_slice(&(SEC_RVA + names_tbl as u32).to_le_bytes());

    let mut img = vec![0u8; SEC_RAW];
    img[0..2].copy_from_slice(b"MZ");
    img[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    img[0x40..0x44].copy_from_slice(b"PE\0\0");
    let coff = 0x44;
    img[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
    img[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
    img[coff + 16..coff + 18].copy_from_slice(&0xF0u16.to_le_bytes());
    let opt = coff + 20;
    img[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
    img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    img[opt + 112..opt + 116].copy_from_slice(&SEC_RVA.to_le_bytes());
    img[opt + 116..opt + 120].copy_from_slice(&(sec.len() as u32).to_le_bytes());
    let s = opt + 0xF0;
    img[s..s + 6].copy_from_slice(b".edata");
    img[s + 8..s + 12].copy_from_slice(&(sec.len() as u32).to_le_bytes());
    img[s + 12..s + 16].copy_from_slice(&SEC_RVA.to_le_bytes());
    img[s + 16..s + 20].copy_from_slice(&(sec.len() as u32).to_le_bytes());
    img[s + 20..s + 24].copy_from_slice(&(SEC_RAW as u32).to_le_bytes());
    img.extend_from_slice(&sec);
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_export_names_of_a_synthetic_pe() {
        let img = synthetic_pe(&["fm27_hook_start", "fm27_hook_star_players_gated"]);
        assert_eq!(
            pe_export_names(&img).unwrap(),
            vec!["fm27_hook_start".to_string(), "fm27_hook_star_players_gated".to_string()]
        );
        assert_eq!(pe_export_names(&synthetic_pe(&[])).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn every_truncation_of_a_valid_image_is_an_error() {
        let img = synthetic_pe(&["fm27_hook_start", "fm27_hook_hero_boosts"]);
        for len in 0..img.len() {
            assert!(pe_export_names(&img[..len]).is_err(), "prefix of {len} bytes must be rejected");
        }
    }

    #[test]
    fn garbage_and_hostile_headers_are_errors_not_panics() {
        assert!(pe_export_names(b"").is_err());
        assert!(pe_export_names(b"MZ_OLD_PRE_SCOPE_HOOK fm27_hook_players_skipped_scope").is_err());
        // Deterministic pseudo-random bytes, with and without an MZ prefix.
        let mut x: u32 = 0x1234_5678;
        for round in 0..64 {
            let mut buf: Vec<u8> = (0..1024)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            if round % 2 == 0 {
                buf[0..2].copy_from_slice(b"MZ");
            }
            let _ = pe_export_names(&buf);
        }
        // e_lfanew pointing far past the end.
        let mut img = synthetic_pe(&["a"]);
        img[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(pe_export_names(&img).is_err());
        // Absurd NumberOfNames.
        let mut img = synthetic_pe(&["a"]);
        img[0x200 + 24..0x200 + 28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(pe_export_names(&img).is_err());
        // Name pointer outside every section, and section raw pointer past the end.
        let mut img = synthetic_pe(&["a"]);
        img[0x200 + 40..0x200 + 44].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert!(pe_export_names(&img).is_err());
        let mut img = synthetic_pe(&["a"]);
        let sec_hdr = 0x58 + 0xF0;
        img[sec_hdr + 20..sec_hdr + 24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(pe_export_names(&img).is_err());
    }
}
