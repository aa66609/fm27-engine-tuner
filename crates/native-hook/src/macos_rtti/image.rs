use std::borrow::Cow;
use std::ops::Range;

pub(super) const ARM64: u32 = 0x0100_000c;
pub(super) const X86_64: u32 = 0x0100_0007;
pub(super) const SEGMENT_64: u32 = 0x19;

pub(super) fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..)?.get(..4)?.try_into().ok()?,
    ))
}

pub(super) fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u64::from_le_bytes(data.get(offset..)?.get(..8)?.try_into().ok()?) as usize)
}

fn name(field: &[u8]) -> &[u8] {
    field.split(|&b| b == 0).next().unwrap_or_default()
}

pub(super) fn commands(header: &[u8]) -> Option<Vec<&[u8]>> {
    if u32_at(header, 0)? != 0xfeed_facf {
        return None;
    }
    let n = u32_at(header, 16)?;
    let mut remaining = header.get(32..)?.get(..u32_at(header, 20)? as usize)?;
    let mut result = Vec::new();
    for _ in 0..n {
        let size = u32_at(remaining, 4)? as usize;
        if size < 8 || size % 8 != 0 {
            return None;
        }
        let (cmd, tail) = remaining.split_at_checked(size)?;
        result.push(cmd);
        remaining = tail;
    }
    remaining.is_empty().then_some(result)
}

fn vm_range(bytes: &[u8], offset: usize, slide: isize) -> Option<Range<usize>> {
    let start = word(bytes, offset)?.checked_add_signed(slide)?;
    Some(start..start.checked_add(word(bytes, offset + 8)?)?)
}

pub(super) enum Reader {
    #[cfg(target_os = "macos")]
    Live,
    #[cfg(test)]
    Mapped(Vec<u8>),
}

pub(super) struct Image {
    pub base: usize,
    pub cpu: u32,
    pub names: Vec<Range<usize>>,
    pub data: Vec<Range<usize>>,
    pub code: Vec<Range<usize>>,
    reader: Reader,
}

impl Image {
    pub fn parse(header: &[u8], base: usize, slide: isize, reader: Reader) -> Option<Self> {
        let cpu = u32_at(header, 4)?;
        if !matches!(cpu, ARM64 | X86_64) {
            return None;
        }
        let mut image = Self {
            base,
            cpu,
            names: vec![],
            data: vec![],
            code: vec![],
            reader,
        };
        let mut text = false;
        let mut fallback = Vec::new();
        for cmd in commands(header)? {
            if u32_at(cmd, 0)? != SEGMENT_64 {
                continue;
            }
            let segname = name(cmd.get(8..24)?);
            let prot = u32_at(cmd, 60)?;
            let executable = prot & 4 != 0;
            let sections = cmd.get(72..)?;
            if sections.len() != 80 * u32_at(cmd, 64)? as usize {
                return None;
            }
            if segname == b"__LINKEDIT" || prot & 1 == 0 {
                continue;
            }
            let segment = vm_range(cmd, 24, slide)?;
            if segment.start < base || segment.len() > 512 * 1024 * 1024 {
                return None;
            }
            if segname == b"__TEXT" && segment.start == base {
                text = true;
            }
            if !executable && !segment.is_empty() {
                image.data.push(segment.clone());
            }
            if sections.is_empty() && !segment.is_empty() {
                fallback.push(segment.clone());
            }
            let mut has_code = false;
            for section in sections.chunks_exact(80) {
                let range = vm_range(section, 32, slide)?;
                if range.start < segment.start || range.end > segment.end {
                    return None;
                }
                if range.is_empty() {
                    continue;
                }
                match name(&section[..16]) {
                    b"__text" if executable => {
                        has_code = true;
                        image.code.push(range);
                    }
                    b"__const" | b"__cstring" if segname == b"__TEXT" => image.names.push(range),
                    b"__text" => (),
                    _ => fallback.push(range),
                }
            }
            if executable && !has_code && !segment.is_empty() {
                image.code.push(segment);
            }
        }
        if image.names.is_empty() {
            image.names = fallback;
        }
        (text && !image.code.is_empty() && !image.data.is_empty()).then_some(image)
    }

    pub fn bytes(&self, addr: usize, len: usize) -> Option<Cow<'_, [u8]>> {
        match &self.reader {
            #[cfg(target_os = "macos")]
            Reader::Live => crate::macos_mem::snapshot(addr, len).map(Cow::Owned),
            #[cfg(test)]
            Reader::Mapped(bytes) => Some(Cow::Borrowed(
                bytes.get(addr.checked_sub(self.base)?..)?.get(..len)?,
            )),
        }
    }

    pub fn executable(&self, addr: usize) -> bool {
        if addr == 0
            || (self.cpu == ARM64 && addr % 4 != 0)
            || !self.code.iter().any(|r| r.contains(&addr))
        {
            return false;
        }
        match self.reader {
            #[cfg(target_os = "macos")]
            Reader::Live => crate::macos_mem::is_address_executable(addr),
            #[cfg(test)]
            Reader::Mapped(_) => true,
        }
    }

    pub fn owner(&self, addr: usize) -> Option<String> {
        match self.reader {
            #[cfg(target_os = "macos")]
            Reader::Live => crate::macos_mem::module_path_for_address(addr),
            #[cfg(test)]
            Reader::Mapped(_) => {
                let _ = addr;
                None
            }
        }
    }
}
