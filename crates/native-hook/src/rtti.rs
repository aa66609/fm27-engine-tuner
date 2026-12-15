//! PE64 section-flag scanner and MSVC x64 RTTI resolver for `GAME_MATCH_BUILDER::vtable[20]`.
//!
//! Never relies on PE section names (sections may be renamed or scrambled). Instead, scans only
//! non-code, non-executable, non-discardable initialized-data sections whose memory ranges pass
//! `VirtualQuery` (`MEM_COMMIT` + readable protection), and validates that `vtable[20]` points
//! into an executable section (`IMAGE_SCN_MEM_EXECUTE`) of `game_plugin.dll`.

#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use crate::logger;
use crate::match_cache::layout::{ExtendedLayoutProbe, ExtendedLayoutVersion};
#[cfg(windows)]
use crate::win32;

/// Target PE module hosting the match engine.
#[cfg(windows)]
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
#[cfg(windows)]
const TARGET_TYPE_NAME: &[u8] = b".?AVGAME_MATCH_BUILDER@@\0";
/// in-match pressing primary universal RTTI target (`MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]`).
pub const PRESSING_TYPE_NAME: &[u8] = b".?AVMATCH_PRESSING_MANAGER_DEFENDER@pressing@simatch@@\0";
/// in-match commentary watched-match fallback RTTI target (`COMMENTARY_SYSTEM::vtable[4]`).
pub const COMMENTARY_TYPE_NAME: &[u8] = b".?AVCOMMENTARY_SYSTEM@simatch@@\0";
/// Option C: `simatch::MATCH_PLAYING_DATA` (`AU` = struct, NOT `AV` = class).
pub const MATCH_PLAYING_DATA_RTTI: &[u8] = b".?AUMATCH_PLAYING_DATA@simatch@@\0";
/// Option C read-only base class: `simatchshared::BASE_PLAYING_DATA` (`AV` = class).
pub const BASE_PLAYING_DATA_RTTI: &[u8] = b".?AVBASE_PLAYING_DATA@simatchshared@@\0";

/// Vtable index of `GAME_MATCH_BUILDER::vtable[1]` (`movzx eax, BYTE PTR [rcx + disp32]; ret`),
/// which returns `1` for live/watched match builds (`0x180cb93b0 -> 0x180e33140(..., 1, 0)`) and
/// `0` for background `FIXTURE_TO_PLAY_FULL` and non-match `mode 1..5` builds.
pub const WATCHED_FLAG_VTABLE_INDEX: usize = 1;

/// Vtable index to wrap for pre-match (`vtable[20]`, byte offset `+0xA0`).
pub const TARGET_VTABLE_INDEX: usize = 20;
/// Vtable index to wrap for in-match pressing (`vtable[1]`, byte offset `+0x08`).
pub const PRESSING_VTABLE_INDEX: usize = 1;
/// Vtable index to wrap for in-match commentary (`vtable[4]`, byte offset `+0x20`).
pub const COMMENTARY_VTABLE_INDEX: usize = 4;
/// Vtable index for In-Possession role suitability evaluation (`vt[1]`, byte offset `+0x08`).
pub const PLAYING_DATA_IP_VTABLE_INDEX: usize = 1;
/// Vtable index for Out-Of-Possession role suitability evaluation (`vt[2]`, byte offset `+0x10`).
pub const PLAYING_DATA_OOP_VTABLE_INDEX: usize = 2;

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

pub const VT20_LAYOUT_PROBE_MAX_LEN: usize = 0x5000;

// Each fixed instruction sequence ends immediately before one little-endian disp32.
// Match the whole region before counting it, including overlapping candidates.
fn unique_vt20_region<const N: usize>(
    code: &[u8],
    parts: [&[u8]; N],
    missing: &'static str,
    ambiguous: &'static str,
) -> Result<[u32; N], &'static str> {
    let len = parts.iter().map(|part| part.len() + 4).sum();
    let mut matches = code.windows(len).filter_map(|mut window| {
        let mut displacements = [0; N];
        for (&part, disp) in parts.iter().zip(&mut displacements) {
            let (bytes, rest) = window.strip_prefix(part)?.split_first_chunk::<4>()?;
            *disp = u32::from_le_bytes(*bytes);
            window = rest;
        }
        Some(displacements)
    });
    let first = matches.next().ok_or(missing)?;
    if matches.next().is_some() {
        return Err(ambiguous);
    }
    Ok(first)
}

// call [rax + slot]; mov [r12 + disp32], ax, including the preceding vptr/this loads.
const fn vt20_write(slot: u8) -> [u8; 14] {
    [
        0x49, 0x8B, 0x07, 0x4C, 0x89, 0xF9, 0xFF, 0x50, slot, 0x66, 0x41, 0x89, 0x84, 0x24,
    ]
}

fn vt20_playing_data_offsets(code: &[u8]) -> Result<[u32; 4], &'static str> {
    const A_HEAD: &[u8; 24] = &[
        0x66, 0x41, 0x0F, 0x11, 0x84, 0x24, 0xA0, 0x01, 0x00, 0x00, 0x49, 0x8B, 0x07, 0x4C,
        0x89, 0xF9, 0xFF, 0x50, 0x38, 0x66, 0x41, 0x89, 0x84, 0x24,
    ];
    const A_M1: [u8; 14] = vt20_write(0x30);
    const A_M2: [u8; 14] = vt20_write(0x28);
    const A_M3: [u8; 14] = vt20_write(0x08);
    const B_HEAD: [u8; 14] = vt20_write(0x20);
    const B_M1: &[u8; 4] = &[0x41, 0x8B, 0x8C, 0x24];
    const B_M2: &[u8; 11] = &[
        0x66, 0x39, 0xC8, 0x0F, 0x4D, 0xC1, 0x66, 0x41, 0x89, 0x84, 0x24,
    ];
    const C_HEAD: &[u8; 16] = &[
        0x49, 0x8B, 0x06, 0x4C, 0x89, 0xF1, 0xFF, 0x90, 0xC0, 0x04, 0x00, 0x00, 0x49, 0x89,
        0x84, 0x24,
    ];
    const CLAMP_ERROR: &str = "missing/ambiguous vt[20] PA/CA clamp signature";

    let [_, rep, _, ca] = unique_vt20_region(
        code,
        [A_HEAD, &A_M1, &A_M2, &A_M3],
        "missing vt[20] Rep/CA signature",
        "ambiguous vt[20] Rep/CA signature",
    )?;
    let [pa, ca1, ca2] =
        unique_vt20_region(code, [&B_HEAD, B_M1, B_M2], CLAMP_ERROR, CLAMP_ERROR)?;
    if ca1 != ca2 || ca1 != ca {
        return Err("vt[20] CA offset mismatch between initial write and clamp");
    }
    let [ppm] = unique_vt20_region(
        code,
        [C_HEAD],
        "missing vt[20] PPM signature",
        "ambiguous vt[20] PPM signature",
    )?;
    Ok([ppm, pa, rep, ca])
}

fn unsupported_layout(detail: &'static str) -> ExtendedLayoutProbe {
    ExtendedLayoutProbe {
        version: ExtendedLayoutVersion::Unsupported,
        detail,
    }
}

/// Identify a Windows playing_data layout from the original builder code, without
/// assuming a particular PE base, instruction position, or order of the three regions.
pub fn parse_windows_vt20_extended_layout(code: &[u8]) -> ExtendedLayoutProbe {
    match vt20_playing_data_offsets(code) {
        Ok([0xE88, 0xF4C, 0xF66, 0xF68]) => ExtendedLayoutProbe {
            version: ExtendedLayoutVersion::Fm27_2_0,
            detail: "matched FM27 27.2.0 playing_data offsets (CA=+0xf68, PA=+0xf4c, Rep=+0xf66, PPM=+0xe88)",
        },
        Ok([0xE68, 0xF2C, 0xF46, 0xF48]) => ExtendedLayoutProbe {
            version: ExtendedLayoutVersion::Fm27_2_1,
            detail: "matched FM27 27.2.1 playing_data offsets (CA=+0xf48, PA=+0xf2c, Rep=+0xf46, PPM=+0xe68)",
        },
        Ok(_) => {
            unsupported_layout("vt[20] playing_data offsets do not match any verified FM27 layout")
        }
        Err(detail) => unsupported_layout(detail),
    }
}

/// Probe only the contiguous readable prefix of the original builder function.
///
/// # Safety
/// For addresses at or above 0x10000 the caller must ensure the readable prefix
/// belongs to one live mapping and remains readable and unmodified during the scan.
#[cfg(windows)]
pub unsafe fn probe_windows_extended_layout(orig_fn_addr: usize) -> ExtendedLayoutProbe {
    if orig_fn_addr < 0x10000 {
        return unsupported_layout("invalid vt[20] function address");
    }
    let ranges = win32::collect_readable_subranges(orig_fn_addr, VT20_LAYOUT_PROBE_MAX_LEN);
    let Some(&(start, len)) = ranges.first() else {
        return unsupported_layout("unreadable vt[20] function");
    };
    if start != orig_fn_addr || len < 128 {
        return unsupported_layout("missing or truncated readable vt[20] prefix");
    }
    // SAFETY: VirtualQuery bounded this prefix; the caller keeps the mapping stable.
    let code = unsafe { std::slice::from_raw_parts(orig_fn_addr as *const u8, len) };
    parse_windows_vt20_extended_layout(code)
}

/// Polling parameters: up to 6000 × 50ms = 5 minutes waiting for `game_plugin.dll`.
#[cfg(windows)]
const MODULE_POLL_ATTEMPTS: usize = 6000;
#[cfg(windows)]
const MODULE_POLL_INTERVAL: Duration = Duration::from_millis(50);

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

#[cfg(windows)]
const DOS_MAGIC: u16 = 0x5A4D;
#[cfg(windows)]
const PE_SIGNATURE: u32 = 0x0000_4550;
#[cfg(windows)]
const MACHINE_AMD64: u16 = 0x8664;
#[cfg(windows)]
const OPT_MAGIC_PE64: u16 = 0x020B;
#[cfg(windows)]
const COL_SIG_X64: u32 = 1;
#[cfg(windows)]
const TYPE_DESCRIPTOR_NAME_OFFSET: usize = 0x10;
#[cfg(windows)]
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

/// Verified dual-slot (`vt[1]` IP + `vt[2]` OOP) vtable target resolved on a single vtable
/// (`simatch::MATCH_PLAYING_DATA` or read-only `simatchshared::BASE_PLAYING_DATA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayingDataVtableTarget {
    pub module_base: usize,
    pub td_rva: u32,
    pub col_rva: u32,
    pub vtable_addr: usize,
    pub vt0_fn_addr: usize,
    pub vt1_slot_addr: usize,
    pub vt1_fn_addr: usize,
    pub vt1_fn_rva: usize,
    pub vt2_slot_addr: usize,
    pub vt2_fn_addr: usize,
    pub vt2_fn_rva: usize,
    pub data_sections_scanned: usize,
    pub exec_sections_found: usize,
}

/// Verified vtable[20] (and optional prologue-verified vtable[1] watched-match getter) discovered
/// via MSVC x64 RTTI.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Populated when `vtable[1]` points outside `game_plugin.dll`'s executable sections
    /// (distinguishes an external hook from a game-update prologue mismatch).
    pub vtable1_external_hook: Option<String>,
    pub data_sections_scanned: usize,
    pub exec_sections_found: usize,
}

#[cfg(any(windows, target_os = "macos", test))]
impl VtableTarget {
    /// Combines the resolved `vtable[20]` slot with the prologue-validated `vtable[1]` watched-flag
    /// getter (`(fn_addr, flag_offset)`), or `None` when the getter failed validation.
    pub(crate) fn from_slot_and_watched_getter(
        t: VtableSlotTarget,
        watched_getter: Option<(usize, u32)>,
        vtable1_external_hook: Option<String>,
    ) -> Self {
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
            vtable1_external_hook,
            data_sections_scanned: t.data_sections_scanned,
            exec_sections_found: t.exec_sections_found,
        }
    }
}

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
enum ProbeOutcome {
    None,
    Valid(usize),
    ExternalHook(String),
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
    unsafe {
        locate_vtable20_in_image_with_owner(base, exec_page_check, win32::module_path_for_address)
    }
}

/// Testable variant of [`locate_vtable20_in_image`] accepting an injectable external module-owner
/// resolver (defaults to [`win32::module_path_for_address`] in production).
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_vtable20_in_image_with_owner<F, M>(
    base: usize,
    exec_page_check: F,
    module_owner_lookup: M,
) -> Result<VtableTarget, String>
where
    F: Fn(usize) -> bool,
    M: Fn(usize) -> Option<String>,
{
    let (slot_target, probe) = unsafe {
        locate_vtable_slot_with_probe(
            base,
            TARGET_TYPE_NAME,
            TARGET_VTABLE_INDEX,
            Some(WATCHED_FLAG_VTABLE_INDEX),
            exec_page_check,
            module_owner_lookup,
        )
    }?;

    let (watched_getter, vtable1_external_hook) = match probe {
        ProbeOutcome::Valid(fn1) => {
            let getter = if win32::is_range_readable(fn1, VTABLE1_PROLOGUE_LEN) {
                let prologue = unsafe { *(fn1 as *const [u8; VTABLE1_PROLOGUE_LEN]) };
                validate_vtable1_prologue(&prologue).map(|flag_offset| (fn1, flag_offset))
            } else {
                None
            };
            (getter, None)
        }
        ProbeOutcome::ExternalHook(diag) => (None, Some(diag)),
        ProbeOutcome::None => (None, None),
    };

    Ok(VtableTarget::from_slot_and_watched_getter(
        slot_target,
        watched_getter,
        vtable1_external_hook,
    ))
}

/// Resolves in-match pressing primary hook `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` inside `base`.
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

/// Resolves in-match commentary watched-match fallback hook `COMMENTARY_SYSTEM::vtable[4]` inside `base`.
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

/// Resolves Option C's `simatch::MATCH_PLAYING_DATA` (`AU` struct) vtable containing BOTH `vt[1]`
/// (IP role suitability evaluator) and `vt[2]` (OOP role suitability evaluator) on the SAME vtable.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_match_playing_data_vtables_in_image<F>(
    base: usize,
    exec_page_check: F,
) -> Result<PlayingDataVtableTarget, String>
where
    F: Fn(usize) -> bool,
{
    unsafe {
        locate_playing_data_vtables_with_owner(
            base,
            MATCH_PLAYING_DATA_RTTI,
            exec_page_check,
            win32::module_path_for_address,
        )
    }
}

/// Resolves Option C's read-only `simatchshared::BASE_PLAYING_DATA` (`AV` class) vtable containing
/// `vtable_addr`, `vt[1]` (pure IP evaluator), and `vt[2]` (pure OOP evaluator).
///
/// **NEVER patch `BASE_PLAYING_DATA`** — its `vtable_addr`, `vt[1]`, and `vt[2]` are strictly
/// read-only targets invoked on stack-allocated `BasePlayingDataShadow` structs.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_base_playing_data_vtables_in_image<F>(
    base: usize,
    exec_page_check: F,
) -> Result<PlayingDataVtableTarget, String>
where
    F: Fn(usize) -> bool,
{
    unsafe {
        locate_playing_data_vtables_with_owner(
            base,
            BASE_PLAYING_DATA_RTTI,
            exec_page_check,
            win32::module_path_for_address,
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
    unsafe {
        locate_vtable_slot_with_probe(
            base,
            type_name,
            vtable_index,
            None,
            exec_page_check,
            win32::module_path_for_address,
        )
    }
    .map(|(slot_target, _)| slot_target)
}

#[cfg(windows)]
struct Pe64RttiCols {
    type_label: String,
    data_ranges: Vec<(usize, usize)>,
    exec_ranges: Vec<(usize, usize)>,
    data_sections_scanned: usize,
    exec_sections_found: usize,
    cols: Vec<(u32, u32, usize)>,
}

#[cfg(windows)]
impl Pe64RttiCols {
    #[inline]
    fn in_exec_section(&self, addr: usize) -> bool {
        self.exec_ranges
            .iter()
            .any(|&(start, end)| addr >= start && addr < end)
    }
}

/// Parses PE64 headers at `base`, classifies initialized-data and executable sections strictly by
/// section flags + `VirtualQuery`, and collects all matching x64 `CompleteObjectLocator` records
/// for `type_name`.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
unsafe fn scan_pe64_rtti_cols(base: usize, type_name: &[u8]) -> Result<Pe64RttiCols, String> {
    if base == 0 {
        return Err("module base is null".to_string());
    }
    if type_name.is_empty() {
        return Err("RTTI type name is empty".to_string());
    }
    let type_label =
        String::from_utf8_lossy(type_name.strip_suffix(&[0]).unwrap_or(type_name)).into_owned();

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
        return Err(format!(
            "unsupported PE machine {machine:#x} (expected AMD64 0x8664)"
        ));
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
        return Err(format!(
            "unsupported optional header magic {opt_magic:#x} (expected PE32+ 0x020B)"
        ));
    }
    let size_of_image = unsafe { read_u32_le(opt_hdr + 0x38) } as usize;
    if size_of_image < 0x1000 {
        return Err(format!("implausible SizeOfImage {size_of_image:#x}"));
    }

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

    let mut cols: Vec<(u32, u32, usize)> = Vec::new();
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

    Ok(Pe64RttiCols {
        type_label,
        data_ranges,
        exec_ranges,
        data_sections_scanned,
        exec_sections_found,
        cols,
    })
}

/// Same resolver as [`locate_vtable_slot_in_image`], additionally reporting the function address
/// stored in sibling slot `probe_index` of the resolved vtable (or an external-hook diagnostic if
/// `probe_index` points outside the image's executable sections) and reporting external module
/// owners when a real vtable's target slot points outside the image's executable sections.
///
/// Only `GAME_MATCH_BUILDER` requests a probe (`vtable[1]` watched-flag getter). The in-match classes
/// pass `None`: `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` is the hooked slot itself, not a getter.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
unsafe fn locate_vtable_slot_with_probe<F, M>(
    base: usize,
    type_name: &[u8],
    vtable_index: usize,
    probe_index: Option<usize>,
    exec_page_check: F,
    module_owner_lookup: M,
) -> Result<(VtableSlotTarget, ProbeOutcome), String>
where
    F: Fn(usize) -> bool,
    M: Fn(usize) -> Option<String>,
{
    let scanned = unsafe { scan_pe64_rtti_cols(base, type_name) }?;

    let last_index = vtable_index.max(probe_index.unwrap_or(0));
    let needed_bytes = (last_index + 2) * std::mem::size_of::<usize>();
    let mut matches: Vec<(VtableSlotTarget, ProbeOutcome)> = Vec::new();
    let mut external_hook_diags: Vec<String> = Vec::new();
    let mut col_ref_hits = 0usize;

    for &(seg_start, seg_len) in &scanned.data_ranges {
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
            for &(td_rva, col_rva, col_addr) in &scanned.cols {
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

                    if scanned.in_exec_section(fn0) {
                        if scanned.in_exec_section(fn_target) && exec_page_check(fn_target) {
                            let probe = match probe_index {
                                None => ProbeOutcome::None,
                                Some(idx) => {
                                    let probe_slot_addr =
                                        vtable_addr + idx * std::mem::size_of::<usize>();
                                    let probe_fn = unsafe { *(probe_slot_addr as *const usize) };
                                    if scanned.in_exec_section(probe_fn)
                                        && exec_page_check(probe_fn)
                                    {
                                        ProbeOutcome::Valid(probe_fn)
                                    } else if !scanned.in_exec_section(probe_fn) {
                                        let owner = module_owner_lookup(probe_fn);
                                        let owner_desc = win32::format_external_module(
                                            probe_fn,
                                            owner.as_deref(),
                                        );
                                        ProbeOutcome::ExternalHook(format!(
                                            "vtable[{idx}] already hooked by {owner_desc}"
                                        ))
                                    } else {
                                        ProbeOutcome::None
                                    }
                                }
                            };

                            let slot_target = VtableSlotTarget {
                                module_base: base,
                                td_rva,
                                col_rva,
                                vtable_addr,
                                vtable_index,
                                slot_addr,
                                orig_fn_addr: fn_target,
                                orig_fn_rva: fn_target - base,
                                data_sections_scanned: scanned.data_sections_scanned,
                                exec_sections_found: scanned.exec_sections_found,
                            };
                            matches.push((slot_target, probe));
                        } else if !scanned.in_exec_section(fn_target) {
                            let owner = module_owner_lookup(fn_target);
                            let owner_desc =
                                win32::format_external_module(fn_target, owner.as_deref());
                            external_hook_diags.push(format!(
                                "vtable[{vtable_index}] already hooked by {owner_desc}"
                            ));
                        }
                    }
                }
            }
            off += 8;
        }
    }

    match matches.len() {
        1 => Ok(matches.into_iter().next().unwrap()),
        0 => {
            let ext_suffix = if external_hook_diags.is_empty() {
                String::new()
            } else {
                format!(" ({})", external_hook_diags.join("; "))
            };
            Err(format!(
                "found {} COL(s) and {} vtable[-1] pointer hit(s) for {}, but none had valid executable vtable[0] & vtable[{vtable_index}]{ext_suffix}",
                scanned.cols.len(),
                col_ref_hits,
                scanned.type_label
            ))
        }
        n => Err(format!(
            "ambiguous RTTI resolution: found {n} valid {} vtable candidates — refusing to patch",
            scanned.type_label
        )),
    }
}

/// Resolves BOTH `vt[1]` (IP) and `vt[2]` (OOP) on the SAME vtable for `type_name`, verifying that
/// `vt[0..=2]` all point into executable sections of the PE64 image and reporting external module
/// owners if `vt[1]` or `vt[2]` points outside the image.
///
/// # Safety
/// `base` must point to a mapped PE64 image in the current process address space.
#[cfg(windows)]
pub unsafe fn locate_playing_data_vtables_with_owner<F, M>(
    base: usize,
    type_name: &[u8],
    exec_page_check: F,
    module_owner_lookup: M,
) -> Result<PlayingDataVtableTarget, String>
where
    F: Fn(usize) -> bool,
    M: Fn(usize) -> Option<String>,
{
    let scanned = unsafe { scan_pe64_rtti_cols(base, type_name) }?;
    let needed_bytes = (PLAYING_DATA_OOP_VTABLE_INDEX + 2) * std::mem::size_of::<usize>();
    let mut matches: Vec<PlayingDataVtableTarget> = Vec::new();
    let mut external_hook_diags: Vec<String> = Vec::new();
    let mut col_ref_hits = 0usize;

    for &(seg_start, seg_len) in &scanned.data_ranges {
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
            for &(td_rva, col_rva, col_addr) in &scanned.cols {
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
                    let vt1_slot_addr =
                        vtable_addr + PLAYING_DATA_IP_VTABLE_INDEX * std::mem::size_of::<usize>();
                    let vt2_slot_addr =
                        vtable_addr + PLAYING_DATA_OOP_VTABLE_INDEX * std::mem::size_of::<usize>();
                    let fn0 = unsafe { *(vtable_addr as *const usize) };
                    let fn1 = unsafe { *(vt1_slot_addr as *const usize) };
                    let fn2 = unsafe { *(vt2_slot_addr as *const usize) };

                    if scanned.in_exec_section(fn0) {
                        let ok0 = exec_page_check(fn0);
                        let ok1 = scanned.in_exec_section(fn1) && exec_page_check(fn1);
                        let ok2 = scanned.in_exec_section(fn2) && exec_page_check(fn2);
                        if ok0 && ok1 && ok2 {
                            matches.push(PlayingDataVtableTarget {
                                module_base: base,
                                td_rva,
                                col_rva,
                                vtable_addr,
                                vt0_fn_addr: fn0,
                                vt1_slot_addr,
                                vt1_fn_addr: fn1,
                                vt1_fn_rva: fn1 - base,
                                vt2_slot_addr,
                                vt2_fn_addr: fn2,
                                vt2_fn_rva: fn2 - base,
                                data_sections_scanned: scanned.data_sections_scanned,
                                exec_sections_found: scanned.exec_sections_found,
                            });
                        } else {
                            if !scanned.in_exec_section(fn1) {
                                let owner = module_owner_lookup(fn1);
                                let owner_desc =
                                    win32::format_external_module(fn1, owner.as_deref());
                                external_hook_diags
                                    .push(format!("vtable[1] already hooked by {owner_desc}"));
                            }
                            if !scanned.in_exec_section(fn2) {
                                let owner = module_owner_lookup(fn2);
                                let owner_desc =
                                    win32::format_external_module(fn2, owner.as_deref());
                                external_hook_diags
                                    .push(format!("vtable[2] already hooked by {owner_desc}"));
                            }
                        }
                    }
                }
            }
            off += 8;
        }
    }

    match matches.len() {
        1 => Ok(matches[0]),
        0 => {
            let ext_suffix = if external_hook_diags.is_empty() {
                String::new()
            } else {
                format!(" ({})", external_hook_diags.join("; "))
            };
            Err(format!(
                "found {} COL(s) and {} vtable[-1] pointer hit(s) for {}, but none had valid executable vtable[0..=2]{ext_suffix}",
                scanned.cols.len(),
                col_ref_hits,
                scanned.type_label
            ))
        }
        n => Err(format!(
            "ambiguous RTTI resolution: found {n} valid {} vtable candidates — refusing to patch",
            scanned.type_label
        )),
    }
}

#[cfg(windows)]
#[inline]
unsafe fn read_u16_le(addr: usize) -> u16 {
    let bytes = unsafe { *(addr as *const [u8; 2]) };
    u16::from_le_bytes(bytes)
}

#[cfg(windows)]
#[inline]
unsafe fn read_u32_le(addr: usize) -> u32 {
    let bytes = unsafe { *(addr as *const [u8; 4]) };
    u32::from_le_bytes(bytes)
}

#[cfg(windows)]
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
        write_u16(img, nt + 6, 5);
        write_u16(img, nt + 20, 0xF0);
        write_u16(img, nt + 24, OPT_MAGIC_PE64);
        write_u32(img, nt + 24 + 0x38, 0x8000);

        let sh = nt + 24 + 0xF0;
        write_section_header(img, sh, b".xtext\0\0", 0x1000, 0x1000, 0x1000, 0x6000_0020);
        write_section_header(img, sh + 40, b".text\0\0\0", 0x1000, 0x2000, 0x1000, 0x4000_0040);
        write_section_header(img, sh + 80, b".xdata\0\0", 0x1000, 0x3000, 0x1000, 0xC000_0040);
        write_section_header(img, sh + 120, b".tls$\0\0\0", 0x1000, 0x4000, 0x1000, 0xE000_0020);
        write_section_header(img, sh + 160, b".reloc\0\0", 0x1000, 0x5000, 0x1000, 0x4200_0040);

        img[0x4010..0x4010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);
        img[0x5010..0x5010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);

        let td_rva: u32 = 0x3100;
        img[0x3110..0x3110 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);

        let col_rva: u32 = 0x2200;
        write_u32(img, 0x2200, COL_SIG_X64);
        write_u32(img, 0x2204, 0);
        write_u32(img, 0x2208, 0);
        write_u32(img, 0x220C, td_rva);
        write_u32(img, 0x2210, 0x2300);
        write_u32(img, 0x2214, col_rva);

        let meta_rva = 0x2400usize;
        let vtable_rva = meta_rva + 8;
        write_usize(img, meta_rva, base + col_rva as usize);
        let fn0_rva = 0x1120usize;
        let fn1_rva = 0x1200usize;
        let fn20_rva = 0x1450usize;
        img[fn1_rva..fn1_rva + VTABLE1_PROLOGUE_LEN]
            .copy_from_slice(&[0x0F, 0xB6, 0x81, 0xDF, 0x01, 0x00, 0x00, 0xC3]);
        write_usize(img, vtable_rva, base + fn0_rva);
        write_usize(img, vtable_rva + WATCHED_FLAG_VTABLE_INDEX * 8, base + fn1_rva);
        write_usize(img, vtable_rva + TARGET_VTABLE_INDEX * 8, base + fn20_rva);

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
        assert_eq!(target.data_sections_scanned, 2);
        assert_eq!(target.exec_sections_found, 2);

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

        img[0x2010..0x2010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x2104, 0);
        write_u32(img, 0x210C, 0x2000);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);

        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1010);
        write_usize(img, 0x2208 + 20 * 8, base + 0x2800);

        let res = unsafe { locate_vtable20_in_image(base, |_| true) };
        assert!(res.is_err(), "vtable[20] pointing into non-executable section must fail");
    }

    #[test]
    fn locates_pressing_and_commentary_vtables_in_synthetic_pe64() {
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

        img[0x3110..0x3110 + PRESSING_TYPE_NAME.len()].copy_from_slice(PRESSING_TYPE_NAME);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x210C, 0x3100);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);
        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1100);
        write_usize(img, 0x2208 + PRESSING_VTABLE_INDEX * 8, base + 0x1140);

        img[0x3210..0x3210 + COMMENTARY_TYPE_NAME.len()].copy_from_slice(COMMENTARY_TYPE_NAME);
        write_u32(img, 0x2300, COL_SIG_X64);
        write_u32(img, 0x230C, 0x3200);
        write_u32(img, 0x2310, 0x2380);
        write_u32(img, 0x2314, 0x2300);
        write_usize(img, 0x2400, base + 0x2300);
        write_usize(img, 0x2408, base + 0x1200);
        write_usize(img, 0x2408 + COMMENTARY_VTABLE_INDEX * 8, base + 0x1280);

        let pressing = unsafe { locate_pressing_vtable1_in_image(base, |_| true) }
            .expect("in-match pressing vtable[1] must resolve");
        assert_eq!(pressing.vtable_index, 1);
        assert_eq!(pressing.orig_fn_rva, 0x1140);
        assert_eq!(pressing.slot_addr, base + 0x2208 + 8);

        let commentary = unsafe { locate_commentary_vtable4_in_image(base, |_| true) }
            .expect("in-match commentary vtable[4] must resolve");
        assert_eq!(commentary.vtable_index, 4);
        assert_eq!(commentary.orig_fn_rva, 0x1280);
        assert_eq!(commentary.slot_addr, base + 0x2408 + 4 * 8);
    }

    #[test]
    fn reports_external_module_owner_for_hooked_vtable20_and_vtable1_probe() {
        let mut backing = vec![0usize; 0x6000 / std::mem::size_of::<usize>()];
        let img = unsafe {
            std::slice::from_raw_parts_mut(backing.as_mut_ptr() as *mut u8, 0x6000)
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
        write_u32(img, nt + 24 + 0x38, 0x6000);

        let sh = nt + 24 + 0xF0;
        write_section_header(img, sh, b".xtls\0\0\0", 0x1000, 0x1000, 0x1000, 0x6000_0020);
        write_section_header(img, sh + 40, b".sxdata\0", 0x2000, 0x2000, 0x2000, 0x4000_0040);

        img[0x2010..0x2010 + TARGET_TYPE_NAME.len()].copy_from_slice(TARGET_TYPE_NAME);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x210C, 0x2000);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);

        let ext_vt20 = 0x7ff8_1111_2222usize;
        let ext_vt1 = 0x7ff8_3333_4444usize;
        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1010); // valid fn0 in .xtls
        write_usize(img, 0x2208 + WATCHED_FLAG_VTABLE_INDEX * 8, base + 0x1200);
        write_usize(img, 0x2208 + TARGET_VTABLE_INDEX * 8, ext_vt20);

        let err = unsafe {
            locate_vtable20_in_image_with_owner(base, |_| true, |addr| {
                (addr == ext_vt20).then(|| r"C:\FM27\BepInEx\plugins\realfootball_native.dll".into())
            })
        }
        .expect_err("externally hooked vtable[20] must fail with module owner diagnostic");
        assert!(
            err.contains("vtable[20] already hooked by C:\\FM27\\BepInEx\\plugins\\realfootball_native.dll (0x7ff811112222)"),
            "unexpected diagnostic: {err}"
        );

        // Now restore valid vtable[20] and simulate an external hook on vtable[1] (Order-A2 probe).
        write_usize(img, 0x2208 + TARGET_VTABLE_INDEX * 8, base + 0x1450);
        write_usize(img, 0x2208 + WATCHED_FLAG_VTABLE_INDEX * 8, ext_vt1);
        let ok = unsafe {
            locate_vtable20_in_image_with_owner(base, |_| true, |addr| {
                (addr == ext_vt1).then(|| r"C:\FM27\BepInEx\plugins\third_party.dll".into())
            })
        }
        .expect("externally hooked vtable[1] must still resolve vtable[20]");
        assert_eq!(ok.orig_fn_rva, 0x1450);
        assert_eq!(ok.vtable1_fn_addr, None);
        assert_eq!(
            ok.vtable1_external_hook.as_deref(),
            Some(r"vtable[1] already hooked by C:\FM27\BepInEx\plugins\third_party.dll (0x7ff833334444)")
        );
    }

    #[test]
    fn locates_match_playing_data_and_base_playing_data_vtables_in_synthetic_pe64() {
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
        write_section_header(img, sh + 80, b".text1\0\0", 0x1000, 0x3000, 0x1000, 0xC000_0040);

        // simatch::MATCH_PLAYING_DATA (AU struct)
        img[0x3110..0x3110 + MATCH_PLAYING_DATA_RTTI.len()]
            .copy_from_slice(MATCH_PLAYING_DATA_RTTI);
        write_u32(img, 0x2100, COL_SIG_X64);
        write_u32(img, 0x210C, 0x3100);
        write_u32(img, 0x2110, 0x2180);
        write_u32(img, 0x2114, 0x2100);
        write_usize(img, 0x2200, base + 0x2100);
        write_usize(img, 0x2208, base + 0x1100); // vt[0] dtor
        write_usize(img, 0x2210, base + 0x1140); // vt[1] IP
        write_usize(img, 0x2218, base + 0x1180); // vt[2] OOP

        // simatchshared::BASE_PLAYING_DATA (AV class)
        img[0x3210..0x3210 + BASE_PLAYING_DATA_RTTI.len()].copy_from_slice(BASE_PLAYING_DATA_RTTI);
        write_u32(img, 0x2300, COL_SIG_X64);
        write_u32(img, 0x230C, 0x3200);
        write_u32(img, 0x2310, 0x2380);
        write_u32(img, 0x2314, 0x2300);
        write_usize(img, 0x2400, base + 0x2300);
        write_usize(img, 0x2408, base + 0x1200); // vt[0] dtor
        write_usize(img, 0x2410, base + 0x1240); // vt[1] pure IP
        write_usize(img, 0x2418, base + 0x1280); // vt[2] pure OOP

        let mpd = unsafe { locate_match_playing_data_vtables_in_image(base, |_| true) }
            .expect("MATCH_PLAYING_DATA (AU) vt[0..=2] must resolve");
        assert_eq!(mpd.vtable_addr, base + 0x2208);
        assert_eq!(mpd.vt0_fn_addr, base + 0x1100);
        assert_eq!(mpd.vt1_slot_addr, base + 0x2210);
        assert_eq!(mpd.vt1_fn_rva, 0x1140);
        assert_eq!(mpd.vt2_slot_addr, base + 0x2218);
        assert_eq!(mpd.vt2_fn_rva, 0x1180);

        let bpd = unsafe { locate_base_playing_data_vtables_in_image(base, |_| true) }
            .expect("BASE_PLAYING_DATA (AV) vt[0..=2] must resolve");
        assert_eq!(bpd.vtable_addr, base + 0x2408);
        assert_eq!(bpd.vt0_fn_addr, base + 0x1200);
        assert_eq!(bpd.vt1_slot_addr, base + 0x2410);
        assert_eq!(bpd.vt1_fn_rva, 0x1240);
        assert_eq!(bpd.vt2_slot_addr, base + 0x2418);
        assert_eq!(bpd.vt2_fn_rva, 0x1280);

        // Corrupt vt[2] with external pointer -> must reject and diagnose module owner.
        let ext_oop = 0x7ff8_cafe_babeusize;
        write_usize(img, 0x2218, ext_oop);
        let err = unsafe {
            locate_playing_data_vtables_with_owner(
                base,
                MATCH_PLAYING_DATA_RTTI,
                |_| true,
                |addr| (addr == ext_oop).then(|| r"C:\mods\realfootball_native.dll".into()),
            )
        }
        .expect_err("externally hooked vt[2] must fail");
        assert!(
            err.contains("vtable[2] already hooked by C:\\mods\\realfootball_native.dll (0x7ff8cafebabe)"),
            "unexpected diagnostic: {err}"
        );

        // Restore vt[2] and corrupt vt[0] outside exec section -> must also reject.
        write_usize(img, 0x2218, base + 0x1180);
        write_usize(img, 0x2208, base + 0x2800);
        let err0 = unsafe { locate_match_playing_data_vtables_in_image(base, |_| true) };
        assert!(err0.is_err(), "vt[0] pointing outside exec section must fail");
    }
}

#[cfg(test)]
mod extended_layout_tests {
    use super::*;
    use ExtendedLayoutVersion::{Fm27_2_0, Fm27_2_1, Unsupported};

    fn synthetic_regions(shift: u32) -> [Vec<u8>; 3] {
        let mut a = vec![0x66, 0x41, 0x0F, 0x11, 0x84, 0x24, 0xA0, 1, 0, 0];
        for (slot, displacement) in [
            (0x38, 0xABCD_1234),
            (0x30, 0xF66 - shift),
            (0x28, 0x1234_ABCD),
            (0x08, 0xF68 - shift),
        ] {
            a.extend([0x49, 0x8B, 7, 0x4C, 0x89, 0xF9, 0xFF, 0x50, slot]);
            a.extend([0x66, 0x41, 0x89, 0x84, 0x24]);
            a.extend(displacement.to_le_bytes());
        }
        let mut b = vec![
            0x49, 0x8B, 7, 0x4C, 0x89, 0xF9, 0xFF, 0x50, 0x20, 0x66, 0x41, 0x89, 0x84, 0x24,
        ];
        b.extend((0xF4C - shift).to_le_bytes());
        b.extend([0x41, 0x8B, 0x8C, 0x24]);
        b.extend((0xF68 - shift).to_le_bytes());
        b.extend([0x66, 0x39, 0xC8, 0x0F, 0x4D, 0xC1, 0x66, 0x41, 0x89, 0x84, 0x24]);
        b.extend((0xF68 - shift).to_le_bytes());
        let mut c = vec![
            0x49, 0x8B, 6, 0x4C, 0x89, 0xF1, 0xFF, 0x90, 0xC0, 4, 0, 0, 0x49, 0x89, 0x84, 0x24,
        ];
        c.extend((0xE88 - shift).to_le_bytes());
        [a, b, c]
    }

    #[test]
    fn vt20_matches_only_verified_profiles_even_with_padding() {
        for (shift, expected) in [(0, Fm27_2_0), (0x20, Fm27_2_1), (0x40, Unsupported)] {
            let [a, b, c] = synthetic_regions(shift);
            let code = [vec![0x90; 31], a, vec![0x90; 75], b, vec![0x90; 51], c].concat();
            assert_eq!(parse_windows_vt20_extended_layout(&code).version, expected);
        }
    }

    #[test]
    fn vt20_rejects_mixed_profiles_and_disagreeing_ca_operands() {
        for (index, shifted) in synthetic_regions(0x20).into_iter().enumerate() {
            let mut regions = synthetic_regions(0);
            regions[index] = shifted;
            let probe = parse_windows_vt20_extended_layout(&regions.concat());
            assert_eq!(probe.version, Unsupported);
        }
        for (region, at) in [(0, 78), (1, 22), (1, 37)] {
            let mut regions = synthetic_regions(0);
            regions[region][at] ^= 1;
            let probe = parse_windows_vt20_extended_layout(&regions.concat());
            assert_eq!(probe.version, Unsupported);
            assert_eq!(
                probe.detail,
                "vt[20] CA offset mismatch between initial write and clamp"
            );
        }
    }

    #[test]
    fn vt20_requires_exactly_one_complete_match_per_region() {
        let regions = synthetic_regions(0x20);
        for (index, region) in regions.iter().enumerate() {
            let mut missing = regions.clone();
            missing[index].clear();
            let probe = parse_windows_vt20_extended_layout(&missing.concat());
            assert_eq!(probe.version, Unsupported);
            let mut duplicate = regions.concat();
            duplicate.extend_from_slice(region);
            let probe = parse_windows_vt20_extended_layout(&duplicate);
            assert_eq!(probe.version, Unsupported);
        }
        let code = regions.concat();
        for end in 0..code.len() {
            let probe = parse_windows_vt20_extended_layout(&code[..end]);
            assert_eq!(probe.version, Unsupported, "truncated at byte {end}");
        }
    }

    #[test]
    fn vt20_checks_every_fixed_byte_and_profile_operand() {
        let code = synthetic_regions(0).concat();
        for i in 0..code.len() {
            let mut changed = code.clone();
            changed[i] ^= 1;
            // Only the unrelated writes at slots 0x38 and 0x28 have wildcard operands.
            let expected = if matches!(i, 24..=27 | 60..=63) {
                Fm27_2_0
            } else {
                Unsupported
            };
            let probe = parse_windows_vt20_extended_layout(&changed);
            assert_eq!(probe.version, expected, "byte {i}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn vt20_probes_readable_memory_and_rejects_low_addresses() {
        let mut code = synthetic_regions(0x20).concat();
        code.resize(VT20_LAYOUT_PROBE_MAX_LEN, 0x90);
        // SAFETY: the entire probe window stays allocated and immutable during the call.
        let probe = unsafe { probe_windows_extended_layout(code.as_ptr() as usize) };
        assert_eq!(probe.version, Fm27_2_1);
        // SAFETY: the low address is rejected without a memory access.
        let invalid = unsafe { probe_windows_extended_layout(0xFFFF) };
        assert_eq!(invalid.version, Unsupported);
    }
}

#[cfg(test)]
mod prologue_tests {
    use super::*;

    #[test]
    fn validates_vtable1_prologue_and_rejects_mismatched_bytes() {
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0xDF, 0x01, 0x00, 0x00, 0xC3]),
            Some(0x1DF)
        );
        assert_eq!(
            validate_vtable1_prologue(&[0x0F, 0xB6, 0x81, 0xEF, 0x01, 0x00, 0x00, 0xC3]),
            Some(0x1EF)
        );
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

    #[test]
    fn option_c_rtti_mangled_names_use_exact_struct_au_and_class_av_tags() {
        assert_eq!(MATCH_PLAYING_DATA_RTTI, b".?AUMATCH_PLAYING_DATA@simatch@@\0");
        assert_eq!(BASE_PLAYING_DATA_RTTI, b".?AVBASE_PLAYING_DATA@simatchshared@@\0");
        assert_eq!(PLAYING_DATA_IP_VTABLE_INDEX, 1);
        assert_eq!(PLAYING_DATA_OOP_VTABLE_INDEX, 2);
    }
}
