#!/usr/bin/env python3
# /// script
# requires-python = ">=3.9"
# dependencies = []
# ///
"""Exercise a trusted native hook build in two short-lived, isolated processes."""

import ctypes
import os
from pathlib import Path
import subprocess
import sys
import tempfile


CONFIGS = {
    'invalid': 'remap 0 2.0 -60.0 1 100\n',
    # A scope-only config starts in Mod Off mode, which does not log "Loaded".
    'valid': 'scope all\nremap 22 2.0 -60.0 -30 127\n',
}
COUNTERS = (
    'fm27_hook_players_remapped',
    'fm27_hook_players_skipped_scope',
    'fm27_hook_star_players_gated',
    'fm27_hook_live_flair_boosts',
    'fm27_hook_hero_boosts',
)


def expect(label, actual, expected):
    # Do not let Python's -O option disable any ABI checks or calls.
    if actual != expected:
        raise AssertionError(f'{label}: expected {expected!r}, got {actual!r}')


def child(mode, dylib, cfg_path, log_path):
    library = ctypes.CDLL(dylib)
    start = library.fm27_hook_start
    start.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
    start.restype = ctypes.c_int32
    for name in COUNTERS:
        counter = getattr(library, name)
        counter.argtypes = []
        counter.restype = ctypes.c_uint64
        expect(name, counter(), 0)

    cfg = cfg_path.encode('utf-8')
    log = log_path.encode('utf-8')
    args = (cfg, len(cfg), log, len(log))
    if mode == 'invalid':
        expect('invalid config', start(*args), 1)
        # The panic fallback also returns 1, but does not emit this warning.
        messages = ('Hook inactive',)
    elif mode == 'valid':
        expect('first start', start(*args), 0)
        expect('second start', start(*args), 3)
        messages = ('FM27 Engine Tuner native hook v', 'Loaded ' + cfg_path)
    else:
        raise ValueError(f'unknown smoke mode: {mode}')
    contents = Path(log_path).read_text(encoding='utf-8')
    for message in messages:
        if message not in contents:
            raise AssertionError(f'{mode}: missing startup log message {message!r}')

    # The Rust worker can outlive the call. Keep library in scope and avoid
    # interpreter teardown on success only; exceptions must reach the parent.
    print(f'{mode}: native hook smoke passed')
    sys.stdout.flush()
    sys.stderr.flush()
    os._exit(0)


def main():
    if len(sys.argv) == 6 and sys.argv[1] == '--child':
        child(*sys.argv[2:])
    elif len(sys.argv) == 2:
        dylib = str(Path(sys.argv[1]).resolve(strict=True))
        with tempfile.TemporaryDirectory() as tmp:
            for mode, config in CONFIGS.items():
                directory = Path(tmp) / mode
                directory.mkdir()
                cfg = directory / 'levers.cfg'
                log = directory / 'FM27EngineTuner.log'
                cfg.write_text(config, encoding='utf-8')
                subprocess.run([sys.executable, __file__, '--child', mode, dylib, str(cfg), str(log)],
                               check=True, timeout=15)
    else:
        raise SystemExit(f'usage: {sys.argv[0]} <path-to-libfm27_engine_hook.dylib>')


if __name__ == '__main__':
    main()
