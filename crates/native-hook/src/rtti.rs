//! PE64 section-flag scanner and MSVC x64 RTTI resolver for `GAME_MATCH_BUILDER::vtable[20]`.
//!
//! Never relies on PE section names (sections may be renamed or scrambled). Instead, scans only
//! non-code, non-executable, non-discardable initialized-data sections whose memory ranges pass
//! `VirtualQuery` (`MEM_COMMIT` + readable protection), and validates that `vtable[20]` points
//! into an executable section (`IMAGE_SCN_MEM_EXECUTE`) of `game_plugin.dll`.

use std::thread;
use std::time::Duration;

use crate::logger;
use crate::win32;

/// Target PE module hosting the match engine.
const GAME_PLUGIN_W: &[u16] = &[
    b'g' as u16,
    b'a' as u16,
    b'm' as u16,
    b'e' as u16,
    b'_' as u16,
    b'p' as u16,
    b'l' as u16,
    b'u' as u16,
    b'g' as u16,
    b'i' as u16,
    b'n' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

/// Decorated MSVC RTTI type name inside `TypeDescriptor::name` (offset `+0x10`).
const TARGET_TYPE_NAME: &[u8] = b".?AVGAME_MATCH_BUILDER@@\0";
/// Plan B-2 primary universal RTTI target (`MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]`).
pub const PRESSING_TYPE_NAME: &[u8] = b".?AVMATCH_PRESSING_MANAGER_DEFENDER@pressing@simatch@@\0";
/// Plan B-1 watched-match fallback RTTI target (`COMMENTARY_SYSTEM::vtable[4]`).
pub const COMMENTARY_TYPE_NAME: &[u8] = b".?AVCOMMENTARY_SYSTEM@simatch@@\0";

/// Vtable index of `GAME_MATCH_BUILDER::vtable[1]` (`movzx eax, BYTE PTR [rcx + disp32]; ret`),
/// which returns `1` for live/watched match builds (`0x180cb93b0 -> 0x180e33140(..., 1, 0)`) and
/// `0` for background `FIXTURE_TO_PLAY_FULL` and non-match `mode 1..5` builds.
pub const WATCHED_FLAG_VTABLE_INDEX: usize = 1;

/// Vtable index to wrap for Plan A (`vtable[20]`, byte offset `+0xA0`).
pub const TARGET_VTABLE_INDEX: usize = 20;
/// Vtable index to wrap for Plan B-2 (`vtable[1]`, byte offset `+0x08`).
pub const PRESSING_VTABLE_INDEX: usize = 1;
/// Vtable index to wrap for Plan B-1 (`vtable[4]`, byte offset `+0x20`).
pub const COMMENTARY_VTABLE_INDEX: usize = 4;

/// Exact byte length of `GAME_MATCH_BUILDER::vtable[1]`'s expected getter sequence:
/// `0f b6 81 <disp32> c3` (`movzx eax, BYTE PTR [rcx + disp32]; ret`).
pub const VTABLE1_PROLOGUE_LEN: usize = 8;

/// Validates the 8-byte x86-64 machine-code sequence of `GAME_MATCH_BUILDER::vtable[1]`:
/// `0f b6 81 <disp32> c3` (`movzx eax, BYTE PTR [rcx + disp32]; ret`).
///
/// Returns `Some(disp32)` when the opcode, `ret`, and plausible struct displacement
/// (`0 < disp32 < 0x10000`, e.g. `0x1DF` on FM 27.2.0) all match.
pub fn validate_vtable1_prologue(bytes: &[u8; VTABLE1_PROLOGUE_LEN]) -> Option<u32> {
    if bytes[0..3] != [0x0F, 0xB6, 0x81] || bytes[7] != 0xC3 {
        return None;
    }
    let disp = u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]);
    if disp == 0 || disp >= 0x10000 {
        return None;
    }
    Some(disp)
}

/// Polling parameters: up to 6000 × 50ms = 5 minutes waiting for `game_plugin.dll`.
const MODULE_POLL_ATTEMPTS: usize = 6000;
const MODULE_POLL_INTERVAL: Duration = Duration::from_millis(50);

// PE section characteristic flags
const IMAGE_SCN_CNT_CODE: u32 = 0x0000_0020;
const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_MEM_DISCARDABLE: u32 = 0x0200_0000;
const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// Mask enforcing: InitializedData SET, Code/Execute/Discardable CLEAR.
const DATA_SECTION_FLAG_MASK: u32 = IMAGE_SCN_CNT_CODE
    | IMAGE_SCN_CNT_INITIALIZED_DATA
    | IMAGE_SCN_MEM_DISCARDABLE
    | IMAGE_SCN_MEM_EXECUTE;

const _: () = assert!(DATA_SECTION_FLAG_MASK == 0x2200_0060);

const DOS_MAGIC: u16 = 0x5A4D; // "MZ"
const PE_SIGNATURE: u32 = 0x0000_4550; // "PE\0\0"
const MACHINE_AMD64: u16 = 0x8664;
const OPT_MAGIC_PE64: u16 = 0x020B;
const COL_SIG_X64: u32 = 1;
const TYPE_DESCRIPTOR_NAME_OFFSET: usize = 0x10;
const COL_SIZE: usize = 24;

/// Verified generic vtable slot target discovered via MSVC x64 RTTI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VtableSlotTarget {
    pub module_base: usize,
    pub td_rva: u32,
    pub col_rva: u32,
    pub vtable_addr: usize,
    pub vtable_index: usize,
    pub slot_addr: usize,
    pub orig_fn_addr: usize,
    pub orig_fn_rva: usize,
    pub data_sections_scanned: usize,
    pub exec_sections_found: usize,
}

/// Verified vtable[20] (and optional prologue-verified vtable[1] watched-match getter) discovered
/// via MSVC x64 RTTI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VtableTarget {
    pub module_base: usize,
    pub td_rva: u32,
    pub col_rva: u32,
    pub vtable_addr: usize,
    pub vtable20_slot_addr: usize,
    pub orig_fn_addr: usize,
    pub orig_fn_rva: usize,
    pub vtable1_fn_addr: Option<usize>,
    pub vtable1_fn_rva: Option<usize>,
    pub vtable1_flag_offset: Option<u32>,
    pub data_sections_scanned: usize,
    pub exec_sections_found: usize,
}

impl VtableTarget {
    /// Combines the resolved `vtable[20]` slot with the prologue-validated `vtable[1]` watched-flag
    /// getter (`(fn_addr, flag_offset)`), or `None` when the getter failed validation.
    fn from_slot_and_watched_getter(t: VtableSlotTarget, watched_getter: Option<(usize, u32)>) -> Self {
        Self {
            module_base: t.module_base,
            td_rva: t.td_rva,
            col_rva: t.col_rva,
            vtable_addr: t.vtable_addr,
            vtable20_slot_addr: t.slot_addr,
            orig_fn_addr: t.orig_fn_addr,
            orig_fn_rva: t.orig_fn_rva,
            vtable1_fn_addr: watched_getter.map(|(fn_addr, _)| fn_addr),
            vtable1_fn_rva: watched_getter.map(|(fn_addr, _)| fn_addr - t.module_base),
            vtable1_flag_offset: watched_getter.map(|(_, flag_offset)| flag_offset),
            data_sections_scanned: t.data_sections_scanned,
            exec_sections_found: t.exec_sections_found,
        }
    }
}

/// Polls for `game_plugin.dll` (up to 5 minutes) and resolves `GAME_MATCH_BUILDER::vtable[20]`.
#[cfg(windows)]
pub fn wait_and_locate_vtable20() -> Result<VtableTarget, String> {
    logger::info("Waiting for game_plugin.dll to load...");

    let mut module_base: usize = 0;
    for attempt in 0..MODULE_POLL_ATTEMPTS {
        let hmod = unsafe { win32::GetModuleHandleW(GAME_PLUGIN_W.as_ptr()) };
        if !hmod.is_null() {
            module_base = hmod as usize;
            logger::info(&format!(
                "Found game_plugin.dll at base {module_base:#x} (after {}ms)",
                attempt * MODULE_POLL_INTERVAL.as_millis() as usize
            ));
            break;
        }
        thread::sleep(MODULE_POLL_INTERVAL);
    }

    if module_base == 0 {
        return Err("Timed out after 5 minutes waiting for game_plugin.dll".to_string());
    }

    // SAFETY: `module_base` is a loaded module handle returned by `GetModuleHandleW`, and every
    // read inside `locate_vtable20_in_image` is validated via `VirtualQuery`.
    unsafe { locate_vtable20_in_image(module_base, win32::is_address_executable) }
}

/// Parses PE64 headers at `base` and resolves `GAME_MATCH_BUILDER::vtable[20]` strictly via
/// section flags + `VirtualQuery` + MSVC x64 RTTI (`TypeDescriptor` -> `CompleteObjectLocator` ->
/// `vtable[-1]` -> `vtable[20]`).
///
/// Also probes `vtable[1]` of the SAME class for the watched-flag getter prologue. A missing or
/// mismatched getter never fails `vtable[20]` discovery: the `vtable1_*` fields are left `None`
/// so `scope watched_only` fails safe.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_vtable20_in_image<F>(base: usize, exec_page_check: F) -> Result<VtableTarget, String>
where
    F: Fn(usize) -> bool,
{
    let (slot_target, fn1) = unsafe {
        locate_vtable_slot_with_probe(
            base,
            TARGET_TYPE_NAME,
            TARGET_VTABLE_INDEX,
            Some(WATCHED_FLAG_VTABLE_INDEX),
            exec_page_check,
        )
    }?;

    let watched_getter = fn1.and_then(|fn1| {
        if !win32::is_range_readable(fn1, VTABLE1_PROLOGUE_LEN) {
            return None;
        }
        let prologue = unsafe { *(fn1 as *const [u8; VTABLE1_PROLOGUE_LEN]) };
        validate_vtable1_prologue(&prologue).map(|flag_offset| (fn1, flag_offset))
    });

    Ok(VtableTarget::from_slot_and_watched_getter(slot_target, watched_getter))
}

/// Resolves Plan B-2 primary hook `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` inside `base`.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_pressing_vtable1_in_image<F>(
    base: usize,
    exec_page_check: F,
) -> Result<VtableSlotTarget, String>
where
    F: Fn(usize) -> bool,
{
    unsafe {
        locate_vtable_slot_in_image(base, PRESSING_TYPE_NAME, PRESSING_VTABLE_INDEX, exec_page_check)
    }
}

/// Resolves Plan B-1 watched-match fallback hook `COMMENTARY_SYSTEM::vtable[4]` inside `base`.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_commentary_vtable4_in_image<F>(
    base: usize,
    exec_page_check: F,
) -> Result<VtableSlotTarget, String>
where
    F: Fn(usize) -> bool,
{
    unsafe {
        locate_vtable_slot_in_image(
            base,
            COMMENTARY_TYPE_NAME,
            COMMENTARY_VTABLE_INDEX,
            exec_page_check,
        )
    }
}

/// Generic PE64 MSVC x64 RTTI vtable slot resolver (strictly section-flag + `VirtualQuery` gated).
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_vtable_slot_in_image<F>(
    base: usize,
    type_name: &[u8],
    vtable_index: usize,
    exec_page_check: F,
) -> Result<VtableSlotTarget, String>
where
    F: Fn(usize) -> bool,
{
    unsafe { locate_vtable_slot_with_probe(base, type_name, vtable_index, None, exec_page_check) }
        .map(|(slot_target, _)| slot_target)
}

/// Same resolver as [`locate_vtable_slot_in_image`], additionally reporting the function address
/// stored in sibling slot `probe_index` of the resolved vtable when that address lies inside an
/// executable section and passes `exec_page_check` (`None` otherwise, or when no probe is requested).
///
/// Only `GAME_MATCH_BUILDER` requests a probe (`vtable[1]` watched-flag getter). The Plan B classes
/// pass `None`: `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` is the hooked slot itself, not a getter.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
unsafe fn locate_vtable_slot_with_probe<F>(
    base: usize,
    type_name: &[u8],
    vtable_index: usize,
    probe_index: Option<usize>,
    exec_page_check: F,
) -> Result<(VtableSlotTarget, Option<usize>), String>
where
    F: Fn(usize) -> bool,
{
    if base == 0 {
        return Err("module base is null".to_string());
    }
    if type_name.is_empty() {
        return Err("RTTI type name is empty".to_string());
    }
    let type_label = String::from_utf8_lossy(type_name.strip_suffix(&[0]).unwrap_or(type_name));

    // 1. Validate DOS header
    if !win32::is_range_readable(base, 0x40) {
        return Err(format!("DOS header at {base:#x} is not readable"));
    }
    let e_magic = unsafe { read_u16_le(base) };
    if e_magic != DOS_MAGIC {
        return Err(format!("invalid DOS magic {e_magic:#x} at {base:#x}"));
    }
    let e_lfanew = unsafe { read_u32_le(base + 0x3C) } as usize;
    if e_lfanew < 0x40 || e_lfanew > 0x10_0000 {
        return Err(format!("implausible e_lfanew {e_lfanew:#x}"));
    }

    // 2. Validate NT headers (Signature + FileHeader + OptionalHeader64 prefix)
    let nt_addr = base
        .checked_add(e_lfanew)
        .ok_or_else(|| "e_lfanew overflow".to_string())?;
    if !win32::is_range_readable(nt_addr, 24 + 0x40) {
        return Err(format!("NT headers at {nt_addr:#x} are not readable"));
    }
    let pe_sig = unsafe { read_u32_le(nt_addr) };
    if pe_sig != PE_SIGNATURE {
        return Err(format!("invalid PE signature {pe_sig:#x}"));
    }

    let file_hdr = nt_addr + 4;
    let machine = unsafe { read_u16_le(file_hdr) };
    if machine != MACHINE_AMD64 {
        return Err(format!("unsupported PE machine {machine:#x} (expected AMD64 0x8664)"));
    }
    let num_sections = unsafe { read_u16_le(file_hdr + 2) } as usize;
    let opt_hdr_size = unsafe { read_u16_le(file_hdr + 16) } as usize;
    if num_sections == 0 || num_sections > 256 || opt_hdr_size < 0x40 {
        return Err(format!(
            "implausible PE header counts (sections={num_sections}, opt_size={opt_hdr_size})"
        ));
    }

    let opt_hdr = nt_addr + 24;
    let opt_magic = unsafe { read_u16_le(opt_hdr) };
    if opt_magic != OPT_MAGIC_PE64 {
        return Err(format!("unsupported optional header magic {opt_magic:#x} (expected PE32+ 0x020B)"));
    }
    let size_of_image = unsafe { read_u32_le(opt_hdr + 0x38) } as usize;
    if size_of_image < 0x1000 {
        return Err(format!("implausible SizeOfImage {size_of_image:#x}"));
    }

    // 3. Parse section headers strictly by characteristics (NEVER by section names!)
    let sec_table = opt_hdr
        .checked_add(opt_hdr_size)
        .ok_or_else(|| "section table address overflow".to_string())?;
    let sec_table_bytes = num_sections * 40;
    if !win32::is_range_readable(sec_table, sec_table_bytes) {
        return Err("PE section table is not readable".to_string());
    }

    let mut data_ranges: Vec<(usize, usize)> = Vec::new();
    let mut exec_ranges: Vec<(usize, usize)> = Vec::new();
    let mut data_sections_scanned = 0usize;
    let mut exec_sections_found = 0usize;

    for i in 0..num_sections {
        let sh = sec_table + i * 40;
        let virtual_size = unsafe { read_u32_le(sh + 8) } as usize;
        let virtual_address = unsafe { read_u32_le(sh + 12) } as usize;
        let size_of_raw_data = unsafe { read_u32_le(sh + 16) } as usize;
        let characteristics = unsafe { read_u32_le(sh + 36) };

        if virtual_address == 0 || virtual_address >= size_of_image {
            continue;
        }
        let raw_span = if virtual_size > 0 {
            virtual_size
        } else {
            size_of_raw_data
        };
        let span = raw_span.min(size_of_image.saturating_sub(virtual_address));
        if span == 0 {
            continue;
        }
        let Some(sec_start) = base.checked_add(virtual_address) else {
            continue;
        };

        if (characteristics & DATA_SECTION_FLAG_MASK) == IMAGE_SCN_CNT_INITIALIZED_DATA {
            let subranges = win32::collect_readable_subranges(sec_start, span);
            if !subranges.is_empty() {
                data_sections_scanned += 1;
                data_ranges.extend(subranges);
            }
        }

        if (characteristics & IMAGE_SCN_MEM_EXECUTE) != 0 {
            if let Some(sec_end) = sec_start.checked_add(span) {
                exec_sections_found += 1;
                exec_ranges.push((sec_start, sec_end));
            }
        }
    }

    if data_ranges.is_empty() {
        return Err(format!(
            "no readable initialized-data sections matched flag mask {DATA_SECTION_FLAG_MASK:#x} (total sections={num_sections})"
        ));
    }
    if exec_ranges.is_empty() {
        return Err(format!(
            "no executable PE sections found (total sections={num_sections})"
        ));
    }

    // 4. Locate TypeDescriptor RVA(s) for `type_name`
    let mut td_rvas: Vec<u32> = Vec::new();
    for &(seg_start, seg_len) in &data_ranges {
        if seg_len < type_name.len() {
            continue;
        }
        let slice = unsafe { std::slice::from_raw_parts(seg_start as *const u8, seg_len) };
        let mut pos = 0usize;
        while pos + type_name.len() <= slice.len() {
            if let Some(rel) = find_subslice(&slice[pos..], type_name) {
                let name_addr = seg_start + pos + rel;
                let name_rva = name_addr - base;
                if name_rva >= TYPE_DESCRIPTOR_NAME_OFFSET {
                    let td_rva_usize = name_rva - TYPE_DESCRIPTOR_NAME_OFFSET;
                    if let Ok(td_rva) = u32::try_from(td_rva_usize) {
                        if !td_rvas.contains(&td_rva) {
                            td_rvas.push(td_rva);
                        }
                    }
                }
                pos += rel + 1;
            } else {
                break;
            }
        }
    }

    if td_rvas.is_empty() {
        return Err(format!(
            "TypeDescriptor for {type_label} not found across {data_sections_scanned} data section(s)"
        ));
    }

    // 5. Locate MSVC x64 CompleteObjectLocator(s): sig==1, offset==0, pTypeDescriptor==td_rva, pSelf==col_rva
    let mut cols: Vec<(u32, u32, usize)> = Vec::new(); // (td_rva, col_rva, col_addr)
    for &(seg_start, seg_len) in &data_ranges {
        let align_pad = (4 - (seg_start & 3)) & 3;
        if seg_len < align_pad + COL_SIZE {
            continue;
        }
        let slice = unsafe { std::slice::from_raw_parts(seg_start as *const u8, seg_len) };
        let mut off = align_pad;
        let limit = seg_len - COL_SIZE;
        while off <= limit {
            let sig = u32::from_le_bytes([
                slice[off],
                slice[off + 1],
                slice[off + 2],
                slice[off + 3],
            ]);
            if sig == COL_SIG_X64 {
                let vtable_offset = u32::from_le_bytes([
                    slice[off + 4],
                    slice[off + 5],
                    slice[off + 6],
                    slice[off + 7],
                ]);
                if vtable_offset == 0 {
                    let p_td = u32::from_le_bytes([
                        slice[off + 12],
                        slice[off + 13],
                        slice[off + 14],
                        slice[off + 15],
                    ]);
                    if td_rvas.contains(&p_td) {
                        let col_addr = seg_start + off;
                        let col_rva_usize = col_addr - base;
                        let p_chd = u32::from_le_bytes([
                            slice[off + 16],
                            slice[off + 17],
                            slice[off + 18],
                            slice[off + 19],
                        ]);
                        let p_self = u32::from_le_bytes([
                            slice[off + 20],
                            slice[off + 21],
                            slice[off + 22],
                            slice[off + 23],
                        ]);
                        if p_self as usize == col_rva_usize
                            && p_chd != 0
                            && (p_chd as usize) < size_of_image
                        {
                            cols.push((p_td, p_self, col_addr));
                        }
                    }
                }
            }
            off += 4;
        }
    }

    if cols.is_empty() {
        return Err(format!(
            "found {} TypeDescriptor(s) ({td_rvas:#x?}) but 0 matching x64 CompleteObjectLocators",
            td_rvas.len()
        ));
    }

    // 6. Locate vtable where vtable[-1] == col_ptr and verify vtable[0] & vtable[vtable_index] are executable
    let in_exec_section = |addr: usize| -> bool {
        exec_ranges
            .iter()
            .any(|&(start, end)| addr >= start && addr < end)
    };

    // vtable[-1] ..= vtable[max(vtable_index, probe_index)]
    let last_index = vtable_index.max(probe_index.unwrap_or(0));
    let needed_bytes = (last_index + 2) * std::mem::size_of::<usize>();
    let mut matches: Vec<(VtableSlotTarget, Option<usize>)> = Vec::new();
    let mut col_ref_hits = 0usize;

    for &(seg_start, seg_len) in &data_ranges {
        let align_pad = (8 - (seg_start & 7)) & 7;
        if seg_len < align_pad + 8 {
            continue;
        }
        let slice = unsafe { std::slice::from_raw_parts(seg_start as *const u8, seg_len) };
        let mut off = align_pad;
        let limit = seg_len - 8;
        while off <= limit {
            let ptr = usize::from_ne_bytes([
                slice[off],
                slice[off + 1],
                slice[off + 2],
                slice[off + 3],
                slice[off + 4],
                slice[off + 5],
                slice[off + 6],
                slice[off + 7],
            ]);
            for &(td_rva, col_rva, col_addr) in &cols {
                if ptr == col_addr {
                    col_ref_hits += 1;
                    let meta_addr = seg_start + off;
                    if !win32::is_range_readable(meta_addr, needed_bytes) {
                        continue;
                    }
                    let vtable_addr = meta_addr + std::mem::size_of::<usize>();
                    let verify_meta = unsafe { *(meta_addr as *const usize) };
                    if verify_meta != col_addr {
                        continue;
                    }
                    let fn0 = unsafe { *(vtable_addr as *const usize) };
                    let slot_addr = vtable_addr + vtable_index * std::mem::size_of::<usize>();
                    let fn_target = unsafe { *(slot_addr as *const usize) };

                    if in_exec_section(fn0) && in_exec_section(fn_target) && exec_page_check(fn_target) {
                        // Optional sibling-slot probe: reported only when it also points into an
                        // executable section/page, and never decides whether this candidate matches.
                        let probe_fn_addr = probe_index.and_then(|idx| {
                            let probe_slot_addr = vtable_addr + idx * std::mem::size_of::<usize>();
                            let probe_fn = unsafe { *(probe_slot_addr as *const usize) };
                            (in_exec_section(probe_fn) && exec_page_check(probe_fn)).then_some(probe_fn)
                        });

                        let slot_target = VtableSlotTarget {
                            module_base: base,
                            td_rva,
                            col_rva,
                            vtable_addr,
                            vtable_index,
                            slot_addr,
                            orig_fn_addr: fn_target,
                            orig_fn_rva: fn_target - base,
                            data_sections_scanned,
                            exec_sections_found,
                        };
                        matches.push((slot_target, probe_fn_addr));
                    }
                }
            }
            off += 8;
        }
    }

    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(format!(
            "found {} COL(s) and {} vtable[-1] pointer hit(s) for {type_label}, but none had valid executable vtable[0] & vtable[{vtable_index}]",
            cols.len(),
            col_ref_hits
        )),
        n => Err(format!(
            "ambiguous RTTI resolution: found {n} valid {type_label} vtable candidates — refusing to patch"
        )),
    }
}

#[inline]
unsafe fn read_u16_le(addr: usize) -> u16 {
    let bytes = unsafe { *(addr as *const [u8; 2]) };
    u16::from_le_bytes(bytes)
}

#[inline]
unsafe fn read_u32_le(addr: usize) -> u32 {
    let bytes = unsafe { *(addr as *const [u8; 4]) };
    u32::from_le_bytes(bytes)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0];
    let last_start = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        if haystack[i] == first && haystack[i..i + needle.len()] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn write_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn write_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn write_usize(buf: &mut [u8], off: usize, v: usize) {
        buf[off..off + std::mem::size_of::<usize>()].copy_from_slice(&v.to_ne_bytes());
    }

    fn write_section_header(
        buf: &mut [u8],
        off: usize,
        name: &[u8; 8],
        vsize: u32,
        va: u32,
        raw_size: u32,
        characteristics: u32,
    ) {
        buf[off..off + 8].copy_from_slice(name);
        write_u32(buf, off + 8, vsize);
        write_u32(buf, off + 12, va);
        write_u32(buf, off + 16, raw_size);
        write_u32(buf, off + 36, characteristics);
    }

    #[test]
    fn locates_vtable20_in_synthetic_pe64_with_scrambled_section_names() {
        // Allocate a synthetic PE64 image aligned to 8 bytes with intentionally scrambled section names:
        //   .xtext (0x60000020) = code
        //   .text  (0x40000040) = rodata (COL + vtable)
        //   .xdata (0xC0000040) = rwdata (TypeDescriptor)
        //   .tls$  (0xE0000020) = virtualized code (must be ignored during data scan!)
        //   .reloc (0x42000040) = discardable data (must be ignored!)
        let mut backing = vec![0usize; 0x8000 / std::mem::size_of::<usize>()];
        let img = unsafe {
            std::slice::from_raw_parts_mut(backing.as_mut_ptr() as *mut u8, 0x8000)
        };
        let base = img.as_ptr() as usize;

        // DOS header
        write_u16(img, 0, DOS_MAGIC);
        write_u32(img, 0x3C, 0x80);

        // NT headers at 0x80
        let nt = 0x80;
        write_u32(img, nt, PE_SIGNATURE);
        write_u16(img, nt + 4, MACHINE_AMD64);
        write_u16(img, nt + 6, 5); // 5 sections
        write_u16(img, nt + 20, 0xF0); // OptionalHeader64 size
        write_u16(img, nt + 24, OPT_MAGIC_PE64);
        write_u32(img, nt + 24 + 0x38, 0x8000); // SizeOfImage

        // Section headers at nt + 24 + 0xF0 = 0x188
        let sh = nt + 24 + 0xF0;
        write_section_header(img, sh, b".xtext\0\0", 0x1000, 0x1000, 0x1000, 0x6000_0020);
        write_section_header(img, sh + 40, b".text\0\0\0", 0x1000, 0x2000, 0x1000, 0x4000_0040);
        write_section_header(img, sh + 80, b".xdata\0\0", 0x1000, 0x3000, 0x1000, 0xC000_0040);
        write_section_header(img, sh + 120, b".tls$\0\0\0", 0x1000, 0x4000, 0x1000, 0xE000_0020);
        write_section_header(img, sh + 160, b".reloc\0\0", 0x1000, 0x5000, 0x1000, 0x4200_0040);

        // Put a decoy TypeDescriptor string inside .tls$ (exec/code) and .reloc (discardable) — must be skipped!
        img[0x4010..0x4010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);
        img[0x5010..0x5010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);

        // Real TypeDescriptor in .xdata at RVA 0x3100 (name at +0x10 = 0x3110)
        let td_rva: u32 = 0x3100;
        img[0x3110..0x3110 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);

        // Real CompleteObjectLocator in .text (rodata!) at RVA 0x2200
        let col_rva: u32 = 0x2200;
        write_u32(img, 0x2200, COL_SIG_X64);
        write_u32(img, 0x2204, 0); // offset == 0
        write_u32(img, 0x2208, 0); // cdOffset == 0
        write_u32(img, 0x220C, td_rva);
        write_u32(img, 0x2210, 0x2300); // pClassDescriptor (non-zero inside image)
        write_u32(img, 0x2214, col_rva); // pSelf == col_rva

        // Real vtable in .text (rodata!) with vtable[-1] at RVA 0x2400, vtable[0] at 0x2408
        let meta_rva = 0x2400usize;
        let vtable_rva = meta_rva + 8;
        write_usize(img, meta_rva, base + col_rva as usize);
        let fn0_rva = 0x1120usize; // inside .xtext
        let fn1_rva = 0x1200usize; // inside .xtext (`movzx eax, byte ptr [rcx + 0x1df]; ret`)
        let fn20_rva = 0x1450usize; // inside .xtext
        img[fn1_rva..fn1_rva + VTABLE1_PROLOGUE_LEN]
            .copy_from_slice(&[0x0F, 0xB6, 0x81, 0xDF, 0x01, 0x00, 0x00, 0xC3]);
        write_usize(img, vtable_rva, base + fn0_rva);
        write_usize(img, vtable_rva + WATCHED_FLAG_VTABLE_INDEX * 8, base + fn1_rva);
        write_usize(img, vtable_rva + TARGET_VTABLE_INDEX * 8, base + fn20_rva);

        // Heap pages are RW (not PAGE_EXECUTE), so pass `|_| true` for page exec predicate while
        // still enforcing the full PE `IMAGE_SCN_MEM_EXECUTE` section check.
        let target = unsafe { locate_vtable20_in_image(base, |_| true) }
            .expect("RTTI resolver should locate synthetic vtable[20]");

        assert_eq!(target.td_rva, td_rva);
        assert_eq!(target.col_rva, col_rva);
        assert_eq!(target.vtable_addr, base + vtable_rva);
        assert_eq!(target.vtable20_slot_addr, base + vtable_rva + 20 * 8);
        assert_eq!(target.orig_fn_rva, fn20_rva);
        assert_eq!(target.vtable1_fn_addr, Some(base + fn1_rva));
        assert_eq!(target.vtable1_fn_rva, Some(fn1_rva));
        assert_eq!(target.vtable1_flag_offset, Some(0x1DF));
        assert_eq!(target.data_sections_scanned, 2); // only .text and .xdata
        assert_eq!(target.exec_sections_found, 2); // .xtext and .tls$

        // Graceful degradation: mismatched vtable[1] prologue keeps vtable[20] discovery succeeding
        // with vtable1_* fields set to None so `scope watched_only` can fail safe cleanly.
        img[fn1_rva] = 0x90;
        let degraded = unsafe { locate_vtable20_in_image(base, |_| true) }
            .expect("vtable[1] prologue mismatch must not fail vtable[20] discovery");
        assert_eq!(degraded.orig_fn_rva, fn20_rva);
        assert_eq!(degraded.vtable1_fn_addr, None);
        assert_eq!(degraded.vtable1_fn_rva, None);
        assert_eq!(degraded.vtable1_flag_offset, None);
    }

    #[test]
    fn rejects_vtable20_pointing_outside_executable_section() {
        let mut backing = vec![0usize; 0x4000 / std::mem::size_of::<usize>()];
        let img = unsafe {
            std::slice::from_raw_parts_mut(backing.as_mut_ptr() as *mut u8, 0x4000)
        };
        let base = img.as_ptr() as usize;

        write_u16(img, 0, DOS_MAGIC);
        write_u32(img, 0x3C, 0x80);
        let nt = 0x80;
        write_u32(img, nt, PE_SIGNATURE);
        write_u16(img, nt + 4, MACHINE_AMD64);
        write_u16(img, nt + 6, 2);
        write_u16(img, nt + 20, 0xF0);
        write_u16(img, nt + 24, OPT_MAGIC_PE64);
        write_u32(img, nt + 24 + 0x38, 0x4000);

        let sh = nt + 24 + 0xF0;
        write_section_header(img, sh, b".xtext\0\0", 0x1000, 0x1000, 0x1000, 0x6000_0020);
        write_section_header(img, sh + 40, b".text\0\0\0", 0x1000, 0x2000, 0x1000, 0x4000_0040);

        // TD + COL + vtable in .text, but vtable[20] points into data section (.text), NOT .xtext!
        img[0x2010..0x2010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x2104, 0);
        write_u32(img, 0x210C, 0x2000);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);

        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1010); // vtable[0] in .xtext
        write_usize(img, 0x2208 + 20 * 8, base + 0x2800); // vtable[20] in data (INVALID!)

        let res = unsafe { locate_vtable20_in_image(base, |_| true) };
        assert!(res.is_err(), "vtable[20] pointing into non-executable section must fail");
    }

    #[test]
    fn locates_plan_b2_pressing_and_plan_b1_commentary_vtables_in_synthetic_pe64() {
        let mut backing = vec![0usize; 0x8000 / std::mem::size_of::<usize>()];
        let img = unsafe {
            std::slice::from_raw_parts_mut(backing.as_mut_ptr() as *mut u8, 0x8000)
        };
        let base = img.as_ptr() as usize;

        write_u16(img, 0, DOS_MAGIC);
        write_u32(img, 0x3C, 0x80);
        let nt = 0x80;
        write_u32(img, nt, PE_SIGNATURE);
        write_u16(img, nt + 4, MACHINE_AMD64);
        write_u16(img, nt + 6, 3);
        write_u16(img, nt + 20, 0xF0);
        write_u16(img, nt + 24, OPT_MAGIC_PE64);
        write_u32(img, nt + 24 + 0x38, 0x8000);

        let sh = nt + 24 + 0xF0;
        write_section_header(img, sh, b".xtls\0\0\0", 0x1000, 0x1000, 0x1000, 0x6000_0020);
        write_section_header(img, sh + 40, b".sxdata\0", 0x1000, 0x2000, 0x1000, 0x4000_0040);
        write_section_header(img, sh + 80, b".rdata\0\0", 0x1000, 0x3000, 0x1000, 0xC000_0040);

        // Plan B-2: PRESSING_TYPE_NAME at TD RVA 0x3100, COL at 0x2100, vtable[-1] at 0x2200
        img[0x3110..0x3110 + PRESSING_TYPE_NAME.len()].copy_from_slice(PRESSING_TYPE_NAME);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x210C, 0x3100);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);
        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1100); // vt[0]
        write_usize(img, 0x2208 + PRESSING_VTABLE_INDEX * 8, base + 0x1140); // vt[1]

        // Plan B-1: COMMENTARY_TYPE_NAME at TD RVA 0x3200, COL at 0x2300, vtable[-1] at 0x2400
        img[0x3210..0x3210 + COMMENTARY_TYPE_NAME.len()].copy_from_slice(COMMENTARY_TYPE_NAME);
        write_u32(img, 0x2300, COL_SIG_X64);
        write_u32(img, 0x230C, 0x3200);
        write_u32(img, 0x2310, 0x2380);
        write_u32(img, 0x2314, 0x2300);
        write_usize(img, 0x2400, base + 0x2300);
        write_usize(img, 0x2408, base + 0x1200); // vt[0]
        write_usize(img, 0x2408 + COMMENTARY_VTABLE_INDEX * 8, base + 0x1280); // vt[4]

        let b2 = unsafe { locate_pressing_vtable1_in_image(base, |_| true) }
            .expect("Plan B-2 pressing vtable[1] must resolve");
        assert_eq!(b2.vtable_index, 1);
        assert_eq!(b2.orig_fn_rva, 0x1140);
        assert_eq!(b2.slot_addr, base + 0x2208 + 8);

        let b1 = unsafe { locate_commentary_vtable4_in_image(base, |_| true) }
            .expect("Plan B-1 commentary vtable[4] must resolve");
        assert_eq!(b1.vtable_index, 4);
        assert_eq!(b1.orig_fn_rva, 0x1280);
        assert_eq!(b1.slot_addr, base + 0x2408 + 4 * 8);
    }
}

#[cfg(test)]
mod prologue_tests {
    use super::*;

    #[test]
    fn validates_vtable1_prologue_and_rejects_mismatched_bytes() {
        // Exact FM 27.2.0 bytes at 0x18457d300 (`movzx eax, BYTE PTR [rcx+0x1df]; ret`)
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0xDF, 0x01, 0x00, 0x00, 0xC3]),
            Some(0x1DF)
        );
        // Future update shifted struct offset (+0x10 -> 0x1EF) still passes cleanly
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0xEF, 0x01, 0x00, 0x00, 0xC3]),
            Some(0x1EF)
        );
        // Rejects wrong opcode, missing `ret`, zero offset, or implausibly large offset (>= 0x10000)
        assert_eq!(
            validate_vtable1_prologue(&[0x48, 0x8B, 0x81, 0xDF, 0x01, 0x00, 0x00, 0xC3]),
            None
        );
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0xDF, 0x01, 0x00, 0x00, 0x90]),
            None
        );
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0x00, 0x00, 0x00, 0x00, 0xC3]),
            None
        );
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0x00, 0x00, 0x01, 0x00, 0xC3]),
            None
        );
    }
}
