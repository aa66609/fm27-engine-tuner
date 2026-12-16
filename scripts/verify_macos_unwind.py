#!/usr/bin/env python3
# /// script
# requires-python = ">=3.9"
# dependencies = []
# ///
"""Audit arm64 macOS unwind metadata or compare the four release artifacts.

Exit codes: 0 pass, 1 invariant violation, 2 malformed/unsupported, 3 usage/I/O.
No host Mach-O tools, native code execution or third-party modules are needed.
"""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import zipfile


MH_DYLIB = 6
MH_EXECUTE = 2
UINT64_MAX = (1 << 64) - 1
MODES = {0: 'none', 0x02000000: 'frameless', 0x03000000: 'dwarf', 0x04000000: 'frame'}
ZIP_MEMBER = 'BepInEx/plugins/FM27EngineTuner/libfm27_engine_hook.dylib'


class FormatError(Exception):
    """This input cannot be fully audited."""


def require(condition, message):
    if not condition:
        raise FormatError(message)


def checked_end(offset, size, limit, label):
    if offset < 0 or size < 0 or offset + size > limit:
        raise FormatError(f'{label} out of bounds: offset={offset:#x}, size={size:#x}, limit={limit:#x}')
    return offset + size


class Reader:
    """Bounded cursor. Subreaders retain section-relative positions for PC-relative fields."""

    def __init__(self, data, pos=0, end=None):
        self.data = data
        self.pos = pos
        self.end = len(data) if end is None else end

    def take(self, size):
        start = self.pos
        self.pos = checked_end(start, size, self.end, 'field')
        return start

    def sub(self, size):
        start = self.take(size)
        return Reader(self.data, start, self.pos)

    def unpack(self, fmt):
        fmt = '<' + fmt
        return struct.unpack_from(fmt, self.data, self.take(struct.calcsize(fmt)))

    def byte(self):
        return self.data[self.take(1)]

    def uint32(self):
        return self.unpack('I')[0]

    def string(self):
        nul = self.data.find(b'\x00', self.pos, self.end)
        require(nul >= 0, 'unterminated augmentation string')
        raw = self.data[self.pos:nul]
        self.pos = nul + 1
        require(raw.isascii(), 'non-ASCII augmentation string')
        return raw.decode('ascii')

    def leb(self, signed=False):
        value = 0
        for shift in range(0, 70, 7):
            byte = self.byte()
            value |= (byte & 0x7F) << shift
            if not byte & 0x80:
                if signed and byte & 0x40:
                    value -= 1 << (shift + 7)
                if signed:
                    require(-(1 << 63) <= value < (1 << 63), 'SLEB128 overflow')
                else:
                    require(value <= UINT64_MAX, 'ULEB128 overflow')
                return value
        raise FormatError('unterminated or oversized LEB128')


def mach_name(raw):
    return raw.split(b'\0', 1)[0].decode('ascii', errors='backslashreplace')


def segment(command, file_size):
    raw, vm, vmsize, fileoff, filesize, _, _, count, _ = command.unpack('16s4Q4I')
    name = mach_name(raw)
    file_end = checked_end(fileoff, filesize, file_size, name + ' file range')
    vm_end = checked_end(vm, vmsize, UINT64_MAX, name + ' VM range')
    checked_end(command.pos, count * 80, command.end, name + ' sections')
    sections = []
    for _ in range(count):
        sect, owner, addr, size, off, _, _, _, flags, _, _, _ = command.unpack('16s16sQQ8I')
        require(mach_name(owner) == name, 'section and segment names disagree')
        key = name + ',' + mach_name(sect)
        require(vm <= addr and addr + size <= vm_end, key + ' outside segment VM range')
        if flags & 0xFF in (1, 0xC, 0x12):  # ZEROFILL, GB_ZEROFILL, THREAD_LOCAL_ZEROFILL
            require(key not in ('__TEXT,__unwind_info', '__TEXT,__eh_frame'), key + ' is zero-fill')
            continue
        require(fileoff <= off and off + size <= file_end, key + ' outside segment file range')
        if name not in ('__LINKEDIT', '__PAGEZERO'):
            sections.append((key, off, size, addr))
    return name, vm, vmsize, sections


def macho(data, filetype):
    reader = Reader(data)
    magic, cpu, subtype, kind, count, size, _, _ = reader.unpack('8I')
    require(magic not in (0xCAFEBABE, 0xBEBAFECA, 0xCAFEBABF, 0xBFBAFECA),
            'FAT/Universal Mach-O is unsupported')
    require(magic == 0xFEEDFACF, 'expected a little-endian 64-bit Mach-O')
    require(cpu == 0x0100000C and subtype & 0x00FFFFFF == 0, 'expected standard arm64')
    require(kind == filetype, f'expected Mach-O filetype {filetype}')
    commands = reader.sub(size)
    require(count <= size // 8, 'too many load commands')
    text = None
    sections = []
    for _ in range(count):
        cmd, length = commands.unpack('II')
        require(length >= 8 and length % 8 == 0, 'invalid load command size')
        command = commands.sub(length - 8)
        if cmd == 0x19:  # LC_SEGMENT_64
            name, vm, vmsize, mapped = segment(command, len(data))
            if name == '__TEXT':
                require(text is None, 'duplicate __TEXT segment')
                text = (vm, vmsize)
            sections.extend(mapped)
    require(commands.pos == commands.end, 'ncmds and sizeofcmds disagree')
    return text, sections


# Compact unwind offsets are relative to the section, except for the arrays in
# a second-level page (page-relative) and functions (relative to __TEXT).
def array(data, start, count, stride, limit, minimum, label):
    require(not count or start >= minimum, label + ' overlaps header')
    end = checked_end(start, count * stride, limit, label)
    return Reader(data, start, end)


def compact_index(data, text_size):
    version, common_off, common_count, personality_off, personality_count, index_off, count = (
        Reader(data).unpack('7I'))
    require(version == 1, 'unsupported compact unwind version')
    require(count >= 2, 'compact unwind index needs a sentinel')
    common = array(data, common_off, common_count, 4, len(data), 28, 'common encodings')
    personalities = array(data, personality_off, personality_count, 4, len(data), 28, 'personalities')
    index = array(data, index_off, count, 12, len(data), 28, 'first-level index')
    tables = sorted((r.pos, r.end) for r in (common, personalities, index) if r.pos < r.end)
    for left, right in zip(tables, tables[1:]):
        require(left[1] <= right[0], 'overlapping compact unwind arrays')
    rows = []
    previous = 0
    for _ in range(count):
        fn, page, lsda = index.unpack('3I')
        require(previous <= fn <= text_size, 'invalid first-level function offset')
        require(lsda <= len(data), 'LSDA index outside __unwind_info')
        require(not page or tables[-1][1] <= page < len(data), 'invalid second-level page offset')
        rows.append((fn, page))
        previous = fn
    require(rows[-1][1] == 0, 'compact unwind sentinel has a page')
    pages = sorted(page for _, page in rows if page)
    require(len(pages) == len(set(pages)), 'duplicate second-level page')
    limits = dict(zip(pages, pages[1:] + [len(data)]))
    # Only the first 256 encodings are addressable by an 8-bit index.
    return [common.uint32() for _ in range(min(common_count, 256))], rows, limits


def page_entries(data, page, end, base, common):
    header = Reader(data, page, end)
    kind, entry_off, count = header.unpack('IHH')
    if kind == 2:  # UNWIND_SECOND_LEVEL_REGULAR
        entries = array(data, page + entry_off, count, 8, end, header.pos, 'regular entries')
        for _ in range(count):
            yield entries.unpack('II')
    elif kind == 3:  # UNWIND_SECOND_LEVEL_COMPRESSED
        local_off, local_count = header.unpack('HH')
        entries = array(data, page + entry_off, count, 4, end, header.pos, 'compressed entries')
        local = array(data, page + local_off, local_count, 4, end, header.pos, 'local encodings')
        if count and local_count:
            require(entries.end <= local.pos or local.end <= entries.pos, 'overlapping page arrays')
        page_encodings = [local.uint32() for _ in range(min(local_count, 256))]
        for _ in range(count):
            packed = entries.uint32()
            idx = packed >> 24
            if idx < len(common):
                encoding = common[idx]
            else:
                idx -= len(common)
                require(idx < len(page_encodings), 'encoding index out of bounds')
                encoding = page_encodings[idx]
            yield base + (packed & 0x00FFFFFF), encoding
    else:
        raise FormatError(f'unknown compact unwind page kind {kind}')


def compact_unwind(data, text, result):
    image_base, text_size = text
    common, rows, limits = compact_index(data, text_size)
    refs = []
    for (first, page), (stop, _) in zip(rows, rows[1:]):
        if not page:
            continue
        previous = first
        for fn, encoding in page_entries(data, page, limits[page], first, common):
            require(previous <= fn < stop, 'function outside compact unwind page interval')
            previous = fn
            mode = MODES.get(encoding & 0x0F000000)
            require(mode is not None, f'unknown arm64 compact encoding {encoding:#x}')
            result['modes'][mode] += 1
            result['entries'] += 1
            if mode == 'dwarf':
                refs.append((image_base + fn, encoding & 0x00FFFFFF))
    return refs


# DW_EH_PE value format and application are independent. In particular a PC
# range is a size, not a second relative pointer.
POINTER_FORMATS = {0: 'Q', 2: 'H', 3: 'I', 4: 'Q', 10: 'h', 11: 'i', 12: 'q'}


def check_encoding(enc, consume_only=False):
    require((enc & 0x0F) in (*POINTER_FORMATS, 1, 9), f'unsupported pointer format {enc:#x}')
    bases = (0, 0x10, 0x20, 0x30, 0x40) if consume_only else (0, 0x10)
    require((enc & 0x70) in bases, f'unsupported pointer base {enc:#x}')
    require(consume_only or not enc & 0x80, 'indirect FDE address is unsupported')


def number(r, fmt):
    if fmt in (1, 9):
        return r.leb(signed=fmt == 9)
    return r.unpack(POINTER_FORMATS[fmt])[0]


def address(r, encoding, vm):
    field_vm = vm + r.pos
    value = number(r, encoding & 0x0F)
    if encoding & 0x10:
        # Mach-O also uses pcrel | absptr for a signed pointer-width delta.
        if encoding == 0x10 and value >= 1 << 63:
            value -= 1 << 64
        value += field_vm
    require(0 <= value <= UINT64_MAX, 'encoded address overflow')
    return value


def cie_header(r):
    version = r.byte()
    require(version in (1, 3, 4), f'unsupported CIE version {version}')
    aug = r.string()
    if version == 4:
        require(r.unpack('BB') == (8, 0), 'unsupported CIE address or segment selector size')
    r.leb()  # code alignment
    r.leb(signed=True)  # data alignment
    if version == 1:
        r.byte()
    else:
        r.leb()
    encoding = 0
    if aug:
        require(aug.startswith('z'), 'unsupported CIE augmentation without z')
        payload = r.sub(r.leb())
        for char in aug[1:]:
            if char == 'P':
                personality = payload.byte()
                check_encoding(personality, consume_only=True)
                number(payload, personality & 0x0F)  # never dereference personality addresses
            elif char == 'L':
                lsda = payload.byte()
                if lsda != 0xFF:  # DW_EH_PE_omit
                    check_encoding(lsda, consume_only=True)
            elif char == 'R':
                encoding = payload.byte()
                check_encoding(encoding)
            elif char != 'S':
                raise FormatError(f'unknown CIE augmentation {char!r}')
        require(payload.pos == payload.end, 'unused CIE augmentation bytes')
    return encoding, bool(aug)


def fde_header(r, vm, encoding, augmented):
    start = address(r, encoding, vm)
    size = number(r, encoding & 0x0F)
    end = checked_end(start, size, UINT64_MAX, 'FDE PC range')
    if augmented:
        r.take(r.leb())  # skip LSDA and other augmentation data, never CFA
    return start, end


# Operand shapes: U/S = unsigned/signed LEB, B = length-prefixed expression,
# A = encoded address, digits = fixed byte count. Undefined opcodes are errors.
CFA_OPERANDS = {
    0x00: '', 0x01: 'A', 0x02: '1', 0x03: '2', 0x04: '4', 0x05: 'UU',
    0x06: 'U', 0x07: 'U', 0x08: 'U', 0x09: 'UU', 0x0A: '', 0x0B: '',
    0x0C: 'UU', 0x0D: 'U', 0x0E: 'U', 0x0F: 'B', 0x10: 'UB', 0x11: 'US',
    0x12: 'US', 0x13: 'S', 0x14: 'UU', 0x15: 'US', 0x16: 'UB',
    0x2D: '', 0x2E: 'U', 0x2F: 'UU', 0x40: '', 0x80: 'U', 0xC0: '',
}
FORBIDDEN = {0xC0: 'DW_CFA_restore', 0x06: 'DW_CFA_restore_extended', 0x07: 'DW_CFA_undefined'}


def sample(result, message):
    if len(result['sample_violations']) < 10:
        result['sample_violations'].append(message)


def operands(r, shape, encoding):
    for operand in shape:
        if operand == 'A':
            number(r, encoding & 0x0F)  # set_loc changes the PC, not which bytes are audited
        elif operand == 'B':
            r.take(r.leb())
        elif operand in ('U', 'S'):
            r.leb(signed=operand == 'S')
        else:
            r.take(int(operand))


def audit_cfa(r, encoding, result, kind, record_start):
    depth = forbidden = 0
    while r.pos < r.end:
        pos = r.pos
        raw = r.byte()
        op = (raw & 0xC0) or raw
        shape = CFA_OPERANDS.get(op)
        require(shape is not None, f'unknown CFA opcode {raw:#x} at __eh_frame+{pos:#x}')
        operands(r, shape, encoding)
        if op == 0x0A:
            depth += 1
        elif op == 0x0B:
            require(depth > 0, f'DW_CFA_restore_state underflow at __eh_frame+{pos:#x}')
            depth -= 1
        elif op in FORBIDDEN:
            forbidden += 1
            sample(result, f'{kind} {record_start:#x}: {FORBIDDEN[op]} at __eh_frame+{pos:#x}')
    result[kind + '_count'] += 1
    if forbidden:
        result[f'forbidden_{kind}_count'] += 1
        result[f'forbidden_{kind}_opcodes'] += forbidden


def eh_frame(data, vm, result):
    records = Reader(data)
    cies = {}
    fdes = {}
    while records.pos < records.end:
        start = records.pos
        length = records.uint32()
        require(length < 0xFFFFFFF0, 'unsupported DWARF64 or reserved record length')
        if length == 0:
            require(not any(data[records.pos:]), 'non-zero trailing __eh_frame data')
            break
        record = records.sub(length)
        pointer = record.uint32()
        if pointer == 0:
            kind = 'cie'
            encoding, augmented = cie_header(record)
            cies[start] = (encoding, augmented)
        else:
            kind = 'fde'
            cie = start + 4 - pointer
            require(cie in cies, f'FDE {start:#x} points to invalid CIE {cie:#x}')
            encoding, augmented = cies[cie]
            fdes[start] = fde_header(record, vm, encoding, augmented)
        audit_cfa(record, encoding, result, kind, start)
    return fdes


def verify(data, result):
    result.update(sha256=hashlib.sha256(data).hexdigest(), size=len(data), entries=0,
                  modes=dict.fromkeys(MODES.values(), 0), cie_count=0, fde_count=0,
                  forbidden_cie_count=0, forbidden_cie_opcodes=0, forbidden_fde_count=0,
                  forbidden_fde_opcodes=0, invalid_dwarf_refs=0, sample_violations=[])
    text, sections = macho(data, MH_DYLIB)
    metadata = {}
    for name, off, size, addr in sections:
        if name in ('__TEXT,__unwind_info', '__TEXT,__eh_frame'):
            require(name not in metadata, 'duplicate ' + name)
            metadata[name] = (data[off:off + size], addr)
    refs = []
    if '__TEXT,__unwind_info' in metadata:
        refs = compact_unwind(metadata['__TEXT,__unwind_info'][0], text, result)
    if not result['entries']:
        sample(result, 'missing __TEXT,__unwind_info or no compact unwind entries')
    fdes = {}
    if '__TEXT,__eh_frame' in metadata:
        payload, vm = metadata['__TEXT,__eh_frame']
        fdes = eh_frame(payload, vm, result)
    elif refs:
        sample(result, 'DWARF entries require __TEXT,__eh_frame')
    for fn, offset in refs:
        if offset in fdes:
            start, end = fdes[offset]
            if start <= fn < end or fn == start == end:
                continue
        result['invalid_dwarf_refs'] += 1
        sample(result, f'function {fn:#x} has invalid FDE reference __eh_frame+{offset:#x}')
    return result['entries'] > 0 and not any(result[k] for k in (
        'forbidden_cie_opcodes', 'forbidden_fde_opcodes', 'invalid_dwarf_refs'))


def zip_matches(path, stage):
    # Use ZipInfo objects, not the last-wins filename lookup. Limit decompression
    # to the expected size and never extract archive paths to disk.
    try:
        with zipfile.ZipFile(path) as archive:
            libs = [item for item in archive.infolist()
                    if item.filename.rstrip('/').casefold().endswith('.dylib')]
            if len(libs) != 1 or libs[0].orig_filename != ZIP_MEMBER:
                return False
            if libs[0].file_size != len(stage):
                return False
            with archive.open(libs[0]) as stream:
                return stream.read(len(stage) + 1) == stage
    except OSError as exc:
        if exc.errno is not None:
            raise
        raise FormatError(f'invalid ZIP stream: {exc}') from exc
    except Exception as exc:
        # zipfile can propagate codec-specific exceptions (zlib, lzma, etc.).
        raise FormatError(f'invalid or unsupported ZIP: {exc}') from exc


def artifacts(args, result):
    release = args.release.read_bytes()
    stage = args.stage.read_bytes()
    app = args.app.read_bytes()
    result.update(sha256=hashlib.sha256(stage).hexdigest(), size=len(stage), embedded_hits=0,
                  section=None, file_offset=None, vm_addr=None, sample_violations=[])
    if not stage or release != stage:
        sample(result, 'release and stage must be nonempty and identical')
    if not zip_matches(args.zip, stage):
        sample(result, 'ZIP must contain only one dylib, at the expected path, identical to stage')
    _, sections = macho(app, MH_EXECUTE)
    for name, off, size, addr in sections:
        if not stage or size < len(stage):
            continue
        hit = app.find(stage, off, off + size)
        while hit != -1:
            if not result['embedded_hits']:
                result.update(section=name, file_offset=hit, vm_addr=addr + hit - off)
            result['embedded_hits'] += 1
            hit = app.find(stage, hit + 1, off + size)
    if not result['embedded_hits']:
        sample(result, 'stage not found in any single file-backed GUI section')
    return not result['sample_violations']


class UsageError(Exception):
    pass


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise UsageError(message)


def parse_args(argv):
    parser = Parser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest='command', required=True)
    audit = commands.add_parser('verify', allow_abbrev=False, help='audit a thin arm64 dylib')
    audit.add_argument('dylib', type=Path)
    compare = commands.add_parser('artifacts', allow_abbrev=False, help='compare packaged dylibs')
    for name in ('release', 'stage', 'zip', 'app'):
        compare.add_argument('--' + name, required=True, type=Path)
    for cmd in (audit, compare):
        cmd.add_argument('--json', action='store_true', help='emit machine-readable JSON')
    return parser.parse_args(argv)


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    result = {}
    try:
        args = parse_args(argv)
        if args.command == 'verify':
            passed = verify(args.dylib.read_bytes(), result)
        else:
            passed = artifacts(args, result)
        code = 0 if passed else 1
    except FormatError as exc:
        code = 2
        result['error'] = str(exc)
    except (UsageError, OSError) as exc:
        code = 3
        result['error'] = str(exc)
    result['status'] = ('pass', 'fail', 'format_error', 'usage_or_io_error')[code]
    if '--json' in argv:
        print(json.dumps(result, sort_keys=True))
    else:
        print(result['status'].upper())
        for key, value in result.items():
            if key == 'sample_violations':
                for message in value:
                    print('  -', message)
            elif key != 'status':
                print(f'  {key}: {value}')
    return code


if __name__ == '__main__':
    sys.exit(main())
