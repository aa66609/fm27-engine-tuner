#!/usr/bin/env python3
# /// script
# requires-python = ">=3.9"
# dependencies = []
# ///
"""Synthetic Mach-O fixtures and opt-in release regressions for the macOS gate."""

import contextlib
import io
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
import warnings
import zipfile

import verify_macos_unwind as gate


BASE = 0x100000000
FN = 0x800
EH = 0x1000
FRAME, FRAMELESS, DWARF = 0x04000000, 0x02000000, 0x03000000
MEMBER = 'BepInEx/plugins/FM27EngineTuner/libfm27_engine_hook.dylib'


def words(*values):
    return struct.pack(f'<{len(values)}I', *values)


def patch(data, offset, value, fmt='I'):
    buf = bytearray(data)
    struct.pack_into('<' + fmt, buf, offset, value)
    return bytes(buf)


def macho(segments, filetype=6):
    """Each segment contains (name, bytes or zero-fill size) pairs."""
    image = bytearray(EH)
    commands = bytearray()
    for i, (segment, sections) in enumerate(segments):
        seg = segment.encode()
        start = 0 if i == 0 else len(image)
        table = bytearray()
        vm_end = len(image)
        for name, payload in sections:
            zero = isinstance(payload, int)
            size = payload if zero else len(payload)
            off = 0 if zero else len(image)
            table += struct.pack('<16s16sQQ8I', name.encode(), seg, BASE + vm_end,
                                 size, off, 0, 0, 0, int(zero), 0, 0, 0)
            vm_end += size
            if not zero:
                image += payload
        prot = 5 if seg == b'__TEXT' else 3
        commands += struct.pack('<II16s4Q4I', 0x19, 72 + len(table), seg,
                                BASE + start, vm_end - start, start, len(image) - start,
                                prot, prot, len(sections), 0) + table
    header = words(0xFEEDFACF, 0x0100000C, 0, filetype, len(segments), len(commands), 0, 0)
    image[:32 + len(commands)] = header + commands
    return bytes(image)


def compact(encodings=(FRAME, FRAMELESS), *, common=(), local=(), indices=None):
    page_off = 28 + 4 * len(common) + 24
    header = words(1, 28, len(common), 28 + 4 * len(common), 0, page_off - 24, 2)
    index = words(FN, page_off, 0, FN + 128, 0, 0)
    if indices is None:
        page = struct.pack('<IHH', 2, 8, len(encodings))
        page += b''.join(words(FN + 4 * i, enc) for i, enc in enumerate(encodings))
    else:
        page = struct.pack('<IHHHH', 3, 12, len(indices), 12 + 4 * len(indices), len(local))
        page += words(*(idx << 24 | 4 * i for i, idx in enumerate(indices))) + words(*local)
    return header + words(*common) + index + page


def dylib(unwind=compact(), eh=None, bss=False):
    sections = []
    if eh is not None:
        sections.append(('__eh_frame', eh))
    if unwind is not None:
        sections.append(('__unwind_info', unwind))
    segments = [('__TEXT', sections)]
    if bss:
        segments.append(('__DATA', [('__bss', 0x80000), ('__common', 32)]))
    return macho(segments)


def record(body):
    return words(len(body)) + body


def block(payload):
    # Fixture lengths fit in a one-byte ULEB.
    return bytes([len(payload)]) + payload


def frames(*, version=1, aug=b'zR', cie=b'', fde=b'', pc=FN, span=1,
           fde_aug=b'', enc=0x1B, fields=None):
    desc = words(0) + bytes([version]) + aug + b'\0'
    if version == 4:
        desc += b'\x08\x00'
    desc += b'\x01\x78' + (b'\x1e' if version == 1 else b'\x9e\x00')
    if aug.startswith(b'z'):
        payloads = {ord('P'): b'\x9b\xc0\x06\x07\x00', ord('L'): b'\x1b', ord('R'): bytes([enc])}
        desc += block(b''.join(payloads.get(c, b'') for c in aug[1:]))
    first = record(desc + cie)
    offset = len(first)
    if fields is None:
        if b'R' in aug:
            fields = struct.pack('<ii', pc - (EH + offset + 8), span)
        else:
            fields = struct.pack('<QQ', BASE + pc, span)
    second = words(offset + 4) + fields
    if aug.startswith(b'z'):
        second += block(fde_aug)
    return first + record(second + fde) + bytes(8), offset


def with_dwarf(**kwargs):
    eh, off = frames(**kwargs)
    return dylib(compact([DWARF | off]), eh)


class CliTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def cli(self, expected, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = gate.main([*map(str, args), '--json'])
        self.assertEqual(code, expected, out.getvalue())
        result = json.loads(out.getvalue())
        self.assertIn('status', result)
        return result

    def verify(self, data, expected=0):
        path = self.root / 'hook.dylib'
        path.write_bytes(data)
        return self.cli(expected, 'verify', path)


class VerifyTests(CliTest):
    def test_thin_and_zero_fill(self):
        for data in (dylib(), dylib(bss=True), patch(dylib(), 8, 0x80000000)):
            result = self.verify(data)
            self.assertEqual(result['size'], len(data))
            self.assertEqual(result['entries'], 2)
            self.assertEqual(result['modes'], dict(none=0, frame=1, frameless=1, dwarf=0))
            self.assertEqual(result['fde_count'], 0)

    def test_architecture_and_commands(self):
        data = dylib()
        for magic in (0xCAFEBABE, 0xBEBAFECA, 0xCAFEBABF, 0xBFBAFECA, 0xCFFAEDFE):
            self.verify(patch(data, 0, magic), 2)
        for off, value in ((4, 0x01000007), (8, 2), (12, 2), (16, 0xFFFFFFFF),
                           (16, 0), (20, len(data)), (36, 4), (36, 151), (36, 64),
                           (96, 2), (104 + 16, 0), (104 + 48, len(data)),
                           (104 + 32, 0), (32 + 48, EH), (32 + 32, EH)):
            with self.subTest(offset=off, value=value):
                self.verify(patch(data, off, value, 'Q' if off == 136 else 'I'), 2)
        self.verify(data[:31], 2)
        self.verify(data[:-1], 2)

    def test_zero_fill_or_duplicate_metadata(self):
        for name in ('__unwind_info', '__eh_frame'):
            self.verify(macho([('__TEXT', [(name, 128)])]), 2)
            self.verify(macho([('__TEXT', [(name, compact()), (name, compact())])]), 2)
        self.verify(macho([('__DATA', [('__unwind_info', compact())])]), 1)

    def test_empty_metadata(self):
        self.verify(dylib(None), 1)
        self.verify(dylib(compact([])), 1)
        self.verify(dylib(patch(compact(), 32, 0)), 1)
        self.verify(dylib(compact([DWARF])), 1)

    def test_bad_compact_tables_and_sentinel(self):
        for off, value in ((0, 2), (4, 9999), (8, 9999), (12, 9999), (16, 9999),
                           (20, 9999), (24, 1), (24, 3), (32, 9999), (36, 9999),
                           (40, FN - 1), (40, 0xFFFFFFFF), (44, 52), (52, 7),
                           (56, 0xFFFF0008), (60, FN + 129), (64, 0x05000000)):
            with self.subTest(offset=off, value=value):
                self.verify(dylib(patch(compact(), off, value)), 2)
        self.verify(dylib(compact()[:27]), 2)

    def test_compressed_common_boundary_and_page_delta(self):
        eh, off = frames(pc=FN + 4)
        info = compact(common=[FRAMELESS], local=[DWARF | off, 0], indices=[0, 1, 2])
        result = self.verify(dylib(info, eh))
        self.assertEqual(result['modes'], dict(none=1, frame=0, frameless=1, dwarf=1))
        self.verify(dylib(compact(common=[FRAME], local=[FRAMELESS], indices=[2])), 2)
        self.verify(dylib(info[:-1], eh), 2)

    def test_multiple_pages(self):
        page1 = struct.pack('<IHHII', 2, 8, 1, FN, FRAME)
        page2 = struct.pack('<IHHHHII', 3, 12, 1, 16, 1, 0, FRAMELESS)
        info = words(1, 28, 0, 28, 0, 28, 3, FN, 64, 0, FN + 4, 80, 0, FN + 8, 0, 0)
        self.assertEqual(self.verify(dylib(info + page1 + page2))['entries'], 2)
        self.verify(dylib(info + page1 + patch(page2, 0, 9)), 2)

    def test_cie_versions_and_relative_address_base(self):
        for version in (1, 3, 4):
            for aug in (b'', b'zR', b'zPLR', b'zSRLP'):
                with self.subTest(version=version, aug=aug):
                    payload = b'\xc0\x06\x07\x3f' if b'L' in aug else b''
                    result = self.verify(with_dwarf(version=version, aug=aug, fde_aug=payload))
                    self.assertEqual((result['cie_count'], result['fde_count']), (1, 1))
                    self.assertEqual(result['invalid_dwarf_refs'], 0)

    def test_pointer_width_pcrel_and_multiple_cies(self):
        # A second pair starts after the first FDE, not after its terminator.
        first, _ = frames(aug=b'', fde=b'\xc0')
        first = first[:-8]
        _, off = frames(enc=0x10)
        field = EH + len(first) + off + 8
        fields = struct.pack('<qQ', FN - field, 1)
        second, _ = frames(enc=0x10, fields=fields)
        info = compact([DWARF | (len(first) + off)])
        result = self.verify(dylib(info, first + second), 1)
        self.assertEqual(result['invalid_dwarf_refs'], 0)
        self.assertEqual(result['forbidden_fde_count'], 1)
        self.assertEqual((result['cie_count'], result['fde_count']), (2, 2))

    def test_pointer_formats(self):
        for fmt, code in ((0, 'Q'), (2, 'H'), (3, 'I'), (4, 'Q'), (10, 'h'), (11, 'i'), (12, 'q')):
            fields = struct.pack('<' + code * 2, 7, 1)
            self.verify(dylib(eh=frames(enc=fmt, fields=fields)[0]))
        for fmt in (1, 9):
            self.verify(dylib(eh=frames(enc=fmt, fields=b'\x87\x00\x01')[0]))
        for enc in (0x9B, 0x2B, 0x3B, 0x4B, 0xFF, 0x05):
            self.verify(with_dwarf(enc=enc), 2)
        self.verify(with_dwarf(span=-1), 2)
        self.verify(with_dwarf(enc=0, fields=struct.pack('<QQ', 2**64 - 1, 2)), 2)

    def test_forbidden_in_cie_and_fde(self):
        for kind in ('cie', 'fde'):
            for program in (b'\xdf', b'\x06\x3f', b'\x07\xc0\x01'):
                with self.subTest(kind=kind, program=program):
                    result = self.verify(with_dwarf(**{kind: program + b'\x0e\x00'}), 1)
                    self.assertEqual(result[f'forbidden_{kind}_count'], 1)
                    self.assertEqual(result[f'forbidden_{kind}_opcodes'], 1)
                    self.assertEqual(result['invalid_dwarf_refs'], 0)
        result = self.verify(with_dwarf(fde=b'\x7f' + b'\xc0' * 17), 1)
        self.assertEqual(result['forbidden_fde_opcodes'], 17)
        self.assertEqual(len(result['sample_violations']), 10)

    def test_unreferenced_fde_is_not_ignored(self):
        result = self.verify(dylib(eh=frames(fde=b'\xc0')[0]), 1)
        self.assertEqual(result['forbidden_fde_count'], 1)
        self.assertEqual(result['modes']['dwarf'], 0)
        self.verify(dylib(eh=frames(fde=b'\x3f')[0]), 2)

    def test_cfa_operands_and_state(self):
        for program in ('0e c0 01', '0f 03 c0 06 07', '0a 0b',
                        '00 40 80 c0 01 01 c0 06 07 00 02 c0 03 06 07 04 c0 06 07 00',
                        '05 06 07 08 06 09 06 07 0c 06 07 0d 06 10 07 01 3f',
                        '11 06 07 12 06 07 13 07 14 06 07 15 06 07 16 07 01 c0 2d 2e 06 2f 06 07'):
            self.verify(with_dwarf(fde=bytes.fromhex(program)))
        result = self.verify(with_dwarf(fde=bytes.fromhex('0e c0 01 c0')), 1)
        self.assertEqual(result['forbidden_fde_opcodes'], 1)
        for program in ('0b', '3f', '06', '07 80', 'c0 3f', '0f 02 01', '10 00 01', '04 00'):
            self.verify(with_dwarf(fde=bytes.fromhex(program)), 2)

    def test_leb_limits(self):
        for op, last in ((b'\x0e', 1), (b'\x13', 0x7f), (b'\x13', 0)):
            self.verify(with_dwarf(fde=op + b'\x80' * 9 + bytes([last])))
            self.verify(with_dwarf(fde=op + b'\x80' * 9 + b'\x02'), 2)
            self.verify(with_dwarf(fde=op + b'\x80' * 10 + b'\x00'), 2)

    def test_bad_records_and_augmentation(self):
        eh, off = frames()
        for data in (eh[:3], eh[:-9], eh[:-1] + b'\x01', words(0xFFFFFFF0),
                     words(0xFFFFFFFF), words(3) + bytes(3), patch(eh, off + 4, off + 3),
                     patch(eh, 15, 127, 'B'), patch(eh, off + 16, 1, 'B'),
                     patch(frames(version=4)[0], 12, 4, 'B'),
                     patch(frames(version=4)[0], 13, 1, 'B')):
            with self.subTest(data=data):
                self.verify(dylib(eh=data), 2)
        for options in (dict(version=2), dict(aug=b'R'), dict(aug=b'zX'), dict(aug=b'z\xff')):
            self.verify(with_dwarf(**options), 2)

    def test_reference_must_hit_record_and_pc(self):
        eh, off = frames()
        for ref in (0, off + 4, len(eh) - 4):
            result = self.verify(dylib(compact([DWARF | ref]), eh), 1)
            self.assertEqual(result['invalid_dwarf_refs'], 1)
        for pc, span in ((FN + 1, 1), (FN - 1, 1), (FN - 1, 0)):
            self.assertEqual(self.verify(with_dwarf(pc=pc, span=span), 1)['invalid_dwarf_refs'], 1)
        self.verify(with_dwarf(span=0))
        self.verify(with_dwarf(pc=FN - 1, span=2))

    def test_cli_usage_io_and_text(self):
        self.cli(3, 'verify', self.root / 'missing')
        self.cli(3, 'verify')
        self.cli(3, 'artifacts')
        path = self.root / 'plain'
        path.write_bytes(dylib())
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(gate.main(['verify', str(path)]), 0)
        self.assertIn('entries', out.getvalue())


class ArtifactTests(CliTest):
    def setUp(self):
        super().setUp()
        self.payload = dylib()
        self.paths = {name: self.root / name for name in ('release', 'stage', 'zip', 'app')}
        for name in ('stage', 'release'):
            self.paths[name].write_bytes(self.payload)
        self.gui('__TEXT')
        self.archive([(MEMBER, self.payload)])

    def gui(self, segment):
        self.paths['app'].write_bytes(macho([(segment, [('__const', b'123' + self.payload)])], 2))

    def archive(self, entries):
        with zipfile.ZipFile(self.paths['zip'], 'w', zipfile.ZIP_DEFLATED) as archive:
            for name, data in entries:
                archive.writestr(name, data)

    def check(self, expected):
        argv = [arg for name, path in self.paths.items() for arg in ('--' + name, path)]
        return self.cli(expected, 'artifacts', *argv)

    def test_single_section_embeddings(self):
        for segment in ('__TEXT', '__DATA_CONST'):
            self.gui(segment)
            result = self.check(0)
            self.assertEqual(result['embedded_hits'], 1)
            self.assertEqual(result['section'], segment + ',__const')
            self.assertEqual(result['file_offset'], EH + 3)
            self.assertEqual(result['vm_addr'], BASE + EH + 3)

    def test_multiple_hits_retain_first_location(self):
        app = macho([('__TEXT', [('__const', b'abc' + self.payload)]),
                     ('__DATA_CONST', [('__const', self.payload)])], 2)
        self.paths['app'].write_bytes(app)
        result = self.check(0)
        self.assertEqual(result['embedded_hits'], 2)
        self.assertEqual(result['section'], '__TEXT,__const')
        self.assertEqual(result['file_offset'], EH + 3)

    def test_wrong_payload_or_empty(self):
        changed = self.payload[:-1] + bytes([self.payload[-1] ^ 1])
        self.paths['release'].write_bytes(changed)
        self.check(1)
        self.paths['release'].write_bytes(self.payload)
        self.paths['stage'].write_bytes(changed)
        self.check(1)
        self.paths['stage'].write_bytes(self.payload)
        self.archive([(MEMBER, changed)])
        self.check(1)
        self.paths['release'].write_bytes(b'')
        self.paths['stage'].write_bytes(b'')
        self.archive([(MEMBER, b'')])
        self.check(1)

    def test_zip_aliases_and_extra_libraries(self):
        self.archive([('README', self.payload)])
        self.check(1)
        for other in (MEMBER, MEMBER.upper(), 'elsewhere/other.dylib'):
            with warnings.catch_warnings():
                warnings.filterwarnings('ignore', message='Duplicate name:')
                self.archive([(MEMBER, self.payload), (other, self.payload)])
            self.check(1)

    def test_not_embedded_in_a_single_file_backed_section(self):
        self.gui('__LINKEDIT')
        self.check(1)
        for sections in ([('__const', b'absent')], [('__bss', len(self.payload))],
                         [('__a', self.payload[:8]), ('__b', self.payload[8:])]):
            self.paths['app'].write_bytes(macho([('__TEXT', sections)], 2) + self.payload)
            self.check(1)

    def test_bad_format_or_missing(self):
        self.paths['app'].write_bytes(dylib())
        self.check(2)
        self.gui('__TEXT')
        self.paths['zip'].write_bytes(b'not zip')
        self.check(2)
        self.paths['zip'].unlink()
        self.check(3)


class GoldenTests(CliTest):
    def golden(self, env, digest, entries, frameless, dwarf, frame, bad_fdes, bad_ops):
        if env not in os.environ:
            self.skipTest(f'{env} not set')
        path = Path(os.environ[env])
        self.assertTrue(path.is_file(), f'{env} is not a file: {path}')
        result = self.cli(1, 'verify', path)
        expected = dict(sha256=digest, entries=entries, invalid_dwarf_refs=0,
                        modes=dict(none=5, frameless=frameless, dwarf=dwarf, frame=frame),
                        cie_count=65, fde_count=dwarf, forbidden_fde_count=bad_fdes,
                        forbidden_fde_opcodes=bad_ops)
        for key, value in expected.items():
            self.assertEqual(result[key], value, key)

    def test_v231(self):
        self.golden('FM27_GOLDEN_V231_DYLIB',
                    '1d17f354c1177daf2261eb56a493573fe1ec43fb3d3f9b56cbe532669b8f7626',
                    1137, 151, 955, 26, 936, 7496)

    def test_v232(self):
        self.golden('FM27_GOLDEN_V232_DYLIB',
                    '6cc6b68b75d3f61f72053a2af6e90b1c6069444ac7ab07bf1fecdd5b2e37ffca',
                    1226, 152, 1040, 29, 1021, 8178)


if __name__ == '__main__':
    unittest.main()
