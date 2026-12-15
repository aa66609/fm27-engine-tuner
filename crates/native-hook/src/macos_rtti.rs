mod image;
#[cfg(test)]
mod offline;
#[cfg(test)]
#[path = "macos_rtti_tests.rs"]
mod tests;

use crate::rtti::{PlayingDataVtableTarget, VtableSlotTarget, VtableTarget};
use image::{ARM64, Image, X86_64, u32_at, word};

const BUILDER: usize = 0;
const PRESSING: usize = 1;
const COMMENTARY: usize = 2;
const MATCH: usize = 3;
const BASE: usize = 4;
const NAMES: [&[u8]; 5] = [
    b"18GAME_MATCH_BUILDER\0",
    b"N7simatch8pressing31MATCH_PRESSING_MANAGER_DEFENDERE\0",
    b"N7simatch17COMMENTARY_SYSTEME\0",
    b"N7simatch18MATCH_PLAYING_DATAE\0",
    b"N13simatchshared17BASE_PLAYING_DATAE\0",
];

fn watched_offset(cpu: u32, code: &[u8]) -> Option<u32> {
    match cpu {
        ARM64 => {
            let load = u32_at(code, 0)?;
            let imm = (load >> 10) & 0xfff;
            (load & 0xffc0_03ff == 0x3940_0000 && u32_at(code, 4)? == 0xd65f_03c0 && imm != 0)
                .then_some(imm)
        }
        X86_64 => {
            let (prefix, suffix) = if code.starts_with(&[0x55, 0x48, 0x89, 0xe5, 0x8a, 0x87]) {
                (6, &[0x5d, 0xc3][..])
            } else if code.starts_with(&[0x8a, 0x87]) {
                (2, &[0xc3][..])
            } else if code.starts_with(&[0x0f, 0xb6, 0x87]) {
                (3, &[0xc3][..])
            } else {
                return None;
            };
            if !code.get(prefix + 4..)?.starts_with(suffix) {
                return None;
            }
            let disp = u32_at(code, prefix)?;
            (1..0x10000).contains(&disp).then_some(disp)
        }
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Primary {
    typeinfo: usize,
    address: usize,
}

/// The address point follows offset_to_top and typeinfo; slots zero and one are D1 and D0.
pub struct MacosImage {
    image: Image,
    tables: [Vec<Primary>; NAMES.len()],
}

/// Both `27.2.0+` and `27.2.1+` (delta `-0x20`) are verified on macOS ARM64 and x86_64.
/// Unreadable ranges, ambiguous markers and unrecognized builds such as `27.2.2+`
/// fail closed to `Unsupported`.
pub fn probe_macos_extended_layout(
    img: &MacosImage,
) -> crate::match_cache::layout::ExtendedLayoutProbe {
    use crate::match_cache::layout::{ExtendedLayoutProbe, ExtendedLayoutVersion};

    let unknown = ExtendedLayoutProbe {
        version: ExtendedLayoutVersion::Unsupported,
        detail: "unrecognized macOS FM27 build version; failing closed",
    };
    let mut has_27_2_0 = false;
    let mut has_27_2_1 = false;
    for range in &img.image.names {
        let Some(bytes) = img.image.bytes(range.start, range.len()) else {
            // An unreadable range could hide a conflicting version marker.
            return unknown;
        };
        for marker in bytes.windows(b"27.2.0+".len()) {
            match marker {
                b"27.2.0+" => has_27_2_0 = true,
                b"27.2.1+" => has_27_2_1 = true,
                _ => (),
            }
        }
    }
    match (has_27_2_0, has_27_2_1) {
        (true, false) => ExtendedLayoutProbe {
            version: ExtendedLayoutVersion::Fm27_2_0,
            detail: "matched macOS FM27 27.2.0+ build signature",
        },
        (false, true) => ExtendedLayoutProbe {
            version: ExtendedLayoutVersion::Fm27_2_1,
            detail: "matched macOS FM27 27.2.1+ build signature (delta=-0x20)",
        },
        (true, true) => ExtendedLayoutProbe {
            version: ExtendedLayoutVersion::Unsupported,
            detail:
                "ambiguous macOS FM27 build signatures (both 27.2.0+ and 27.2.1+); failing closed",
        },
        (false, false) => unknown,
    }
}

fn find_names(image: &Image) -> Result<Vec<(usize, usize)>, String> {
    let mut found = Vec::new();
    for range in &image.names {
        let bytes = image
            .bytes(range.start, range.len())
            .ok_or("unreadable RTTI names")?;
        for (i, &b) in bytes.iter().enumerate() {
            if b != b'N' && b != b'1' {
                continue;
            }
            for (class, name) in NAMES.iter().enumerate() {
                if bytes[i..].starts_with(name) {
                    found.push((range.start + i, class));
                }
            }
        }
    }
    Ok(found)
}

impl MacosImage {
    fn scan(image: Image) -> Result<Self, String> {
        let names = find_names(&image)?;
        let mut data = Vec::new();
        for range in &image.data {
            if range.start % 8 != 0 {
                return Err("unaligned data segment".into());
            }
            let bytes = image
                .bytes(range.start, range.len())
                .ok_or("unreadable RTTI data")?;
            data.push((range.start, bytes));
        }
        let mut typeinfos = Vec::new();
        for (base, bytes) in &data {
            for (i, slot) in bytes.chunks_exact(8).enumerate().skip(1) {
                let value = u64::from_le_bytes(slot.try_into().unwrap()) as usize;
                if let Some(&(_, class)) = names.iter().find(|&&(name, _)| value == name) {
                    typeinfos.push((base + i * 8 - 8, class));
                }
            }
        }
        let mut tables: [Vec<Primary>; NAMES.len()] = Default::default();
        for (base, bytes) in &data {
            for (i, slot) in bytes.chunks_exact(8).enumerate().skip(1) {
                let value = u64::from_le_bytes(slot.try_into().unwrap()) as usize;
                let Some(&(typeinfo, class)) = typeinfos.iter().find(|&&(ti, _)| value == ti)
                else {
                    continue;
                };
                if word(bytes, i * 8 - 8) != Some(0) {
                    continue;
                }
                let first = (i + 1) * 8;
                if [first, first + 8]
                    .into_iter()
                    .all(|at| word(bytes, at).is_some_and(|f| image.executable(f)))
                {
                    tables[class].push(Primary {
                        typeinfo,
                        address: base + first,
                    });
                }
            }
        }
        drop(data);
        Ok(Self { image, tables })
    }

    fn slot(&self, class: usize, index: usize) -> Result<VtableSlotTarget, String> {
        let [primary] = self.tables[class].as_slice() else {
            return Err(format!(
                "expected one primary vtable for {}, found {}",
                String::from_utf8_lossy(&NAMES[class][..NAMES[class].len() - 1]),
                self.tables[class].len()
            ));
        };
        let vtable_addr = primary.address;
        let slot_addr = vtable_addr.checked_add(index * 8).ok_or("slot overflow")?;
        if !self
            .image
            .data
            .iter()
            .any(|r| r.contains(&vtable_addr) && r.end - vtable_addr >= (index + 1) * 8)
        {
            return Err("slot outside data segment".into());
        }
        let orig_fn_addr = self.pointer(slot_addr)?;
        if !self.image.executable(orig_fn_addr) {
            let path = self.image.owner(orig_fn_addr);
            return Err(format!(
                "vt[{index}] outside executable code: {}",
                crate::win32::format_external_module(orig_fn_addr, path.as_deref())
            ));
        }
        let module_base = self.image.base;
        let rva = |addr: usize| u32::try_from(addr - module_base).map_err(|_| "RVA overflow");
        Ok(VtableSlotTarget {
            module_base,
            td_rva: rva(primary.typeinfo)?,
            col_rva: rva(vtable_addr - 16)?,
            vtable_addr,
            vtable_index: index,
            slot_addr,
            orig_fn_addr,
            orig_fn_rva: orig_fn_addr - module_base,
            data_sections_scanned: self.image.data.len(),
            exec_sections_found: self.image.code.len(),
        })
    }

    fn pointer(&self, addr: usize) -> Result<usize, String> {
        self.image
            .bytes(addr, 8)
            .and_then(|b| word(&b, 0))
            .ok_or_else(|| format!("unreadable pointer at {addr:#x}"))
    }

    fn builder(&self) -> Result<VtableTarget, String> {
        let target = self.slot(BUILDER, 21)?;
        let addr = self.pointer(target.vtable_addr + 2 * 8)?;
        let mut external = None;
        let getter = if self.image.executable(addr) {
            let len = if self.image.cpu == ARM64 { 8 } else { 12 };
            let available = self
                .image
                .code
                .iter()
                .find(|r| r.contains(&addr))
                .map_or(0, |r| r.end - addr);
            self.image
                .bytes(addr, len.min(available))
                .and_then(|b| watched_offset(self.image.cpu, &b))
                .map(|offset| (addr, offset))
        } else {
            let path = self.image.owner(addr);
            external = Some(crate::win32::format_external_module(addr, path.as_deref()));
            None
        };
        Ok(VtableTarget::from_slot_and_watched_getter(
            target, getter, external,
        ))
    }

    fn playing_data(&self, class: usize) -> Result<PlayingDataVtableTarget, String> {
        let ip = self.slot(class, 2)?;
        let oop = self.slot(class, 3)?;
        Ok(PlayingDataVtableTarget {
            module_base: ip.module_base,
            td_rva: ip.td_rva,
            col_rva: ip.col_rva,
            vtable_addr: ip.vtable_addr,
            vt0_fn_addr: self.pointer(ip.vtable_addr)?,
            vt1_slot_addr: ip.slot_addr,
            vt1_fn_addr: ip.orig_fn_addr,
            vt1_fn_rva: ip.orig_fn_rva,
            vt2_slot_addr: oop.slot_addr,
            vt2_fn_addr: oop.orig_fn_addr,
            vt2_fn_rva: oop.orig_fn_rva,
            data_sections_scanned: ip.data_sections_scanned,
            exec_sections_found: ip.exec_sections_found,
        })
    }
}

pub fn locate_pressing_vtable_macos(img: &MacosImage) -> Result<VtableSlotTarget, String> {
    img.slot(PRESSING, 2)
}

pub fn locate_commentary_vtable_macos(img: &MacosImage) -> Result<VtableSlotTarget, String> {
    img.slot(COMMENTARY, 5)
}

pub fn locate_base_playing_data_vtables_macos(
    img: &MacosImage,
) -> Result<PlayingDataVtableTarget, String> {
    img.playing_data(BASE)
}

pub fn locate_match_playing_data_vtables_macos(
    img: &MacosImage,
) -> Result<PlayingDataVtableTarget, String> {
    img.playing_data(MATCH)
}

#[cfg(target_os = "macos")]
pub fn wait_and_locate_vtable20_macos() -> Result<(MacosImage, VtableTarget), String> {
    use crate::macos_mem::{game_plugin, snapshot};
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let Some((base, slide)) = game_plugin() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let head = snapshot(base, 32).ok_or("unreadable Mach-O header")?;
        let len = u32_at(&head, 20)
            .filter(|n| *n <= 1024 * 1024)
            .ok_or("invalid sizeofcmds")?;
        let header = snapshot(base, 32 + len as usize).ok_or("unreadable load commands")?;
        let image = Image::parse(&header, base, slide, image::Reader::Live)
            .ok_or("invalid Mach-O layout")?;
        let expected = if cfg!(target_arch = "aarch64") {
            ARM64
        } else {
            X86_64
        };
        if image.cpu != expected {
            return Err("unexpected game_plugin architecture".into());
        }
        let img = MacosImage::scan(image)?;
        let builder = img.builder()?;
        return Ok((img, builder));
    }
    Err("timeout waiting for game_plugin".into())
}
