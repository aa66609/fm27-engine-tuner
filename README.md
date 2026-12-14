# FM27 Engine Tuner

**English** · [繁體中文](docs/README.zh-TW.md) · [简体中文](docs/README.zh-CN.md) · [한국어](docs/README.ko.md) · [日本語](docs/README.ja.md)

A desktop attribute tuner and BepInEx 6 plugin for Football Manager 27 (FM 27.2.0+). I built it because vanilla FM27 compresses technical and mental attributes so heavily that raw pace and jumping end up deciding too many matches. The Rust + GPUI app shows how each rating actually maps into the match engine, lets you tweak curves or cross-attribute blends, and deploys changes straight into your next match without restarting the game.

![FM27 Engine Tuner inspecting #38 Technique on Balanced](assets/docs/gui-technical-en.png)
*The Windows workbench looking at `#38 Technique` on the `Balanced` preset: 54 modifiable attributes on the left, live vanilla vs. tuned curves in the middle, and match-engine usage notes on the right.*

---

## Why vanilla FM27 feels dominated by Pace and Jumping

Three things in the default match engine combine to flatten technical and mental quality while letting physical stats carry far more weight than their 1–20 numbers suggest.

### 1. Asymmetric Stage-1 compression

Before an attribute reaches the main 1–50 match curve, the engine runs a category floor that squeezes technical and mental stats much harder than physical ones:

- **Technical (`0.60x + 40`)**: a rating of 1 already starts at output **22**, while 20 reaches **50**. The whole 1–20 range only spans **28** points.
- **Vision & Composure (`0.70x + 30`)**: output runs **17–50** (span **33**).
- **Mental (`0.75x + 25`)**: output runs **14–50** (span **36**).
- **Physical (`0.90x + 10`)**: barely compressed at all, running **7–50** (span **43**), and **Jumping Reach** skips pre-compression altogether.

### 2. Steady physics vs. random dice rolls

Physical attributes are read almost deterministically on every tick. **Pace** is deterministic **99.4%** of the time (only 1 random check out of 156), **Jumping Reach** and **Stamina** are **100%**, and **Acceleration** is **85.7%**. They show up reliably on every sprint and aerial duel.

Mental and technical attributes work very differently: **93.0%** of mental checks and **62.0%** of technical checks go through a random dice roll before the player acts. That includes **Decisions (96%)**, **Anticipation (95%)**, **Marking (99%)**, **Positioning (98%)**, **Vision (82%)**, and **Technique (77%)**. Put heavy randomness on top of a 28-point technical gap, and raw pace easily drowns out a better passer or reader of the game.

### 3. Physical-heavy formulas and FM 27.2.0's `<= 100` cap

Several key contest formulas already lean physical. A 1v1 chase-down tackle weighs **83.3% physical stats vs. 16.7% Tackling**, cross target selection weighs **3x Jumping Reach vs. 1x Heading**, and going from Stamina 1 to 20 only changes drain rate from `1.11x` to `0.92x`.

FM 27.2.0 added another wrinkle: non-foot attributes are now capped at `<= 100` before Stage 1 runs. Older mods that pushed ratings past 100 ended up flattening everyone from FM 16 to FM 20 onto the exact same ceiling. In v2.1.0, presets use a **dual-anchor** curve instead. Expanding categories (Technical, Vision/Composure, Mental) anchor **FM 20 at raw `100`** and stretch the lower end into the negative range, which the game leaves unclamped. Pace and Acceleration stay anchored at **FM 12 (raw `60`)** and gently compress. Every point from 1 to 20 stays distinct, with no flat-top at the elite end.

---

## How attributes flow into a match

```mermaid
flowchart LR
    A["Player Attributes (FM 1-20)"] --> B["FM27 Engine Tuner (Mix + Dual-Anchor Remap)"]
    B --> C["FM 27.2.0 Cap (<= 100)"]
    C --> D["Stage 1 Category Compression"]
    D --> E["Stage 2 Match Curves"]
    E --> F["Steady Physics vs. Dice Roll"]
    F --> G["On-Pitch Action"]

    H["Hot-Reload Between Matches (levers.cfg)"] -.-> B
    I["Layout Safety Check (Auto-Disable on Mismatch)"] -.-> B
```

---

## Mental vs. Technical vs. Physical comparison

### Category summary

| Category | Stage-1 Compression | Dice Roll % | Vanilla Span (`1–20`) | `Balanced` Span (`1–20`) | What `Balanced` changes |
|---|---|---:|:---:|:---:|---|
| **Technical** *(Technique, Passing, Dribbling, Finishing, etc.)* | `0.60x + 40` | **62.0%** *(Technique 77%)* | `22–50` **(28)** | `3–50` **(47)** | Undoes compression (`1.65x - 65`, FM 20 anchor) and blends Technique, Composure, and Vision |
| **Vision & Composure** | `0.70x + 30` | **82%–85%** | `17–50` **(33)** | `2–50` **(48)** | Widens playmaker gap (`1.45x - 45`, FM 20 anchor) with Passing and Decisions feeds |
| **Mental** *(Decisions, Anticipation, Positioning, Marking, etc.)* | `0.75x + 25` | **93.0%** *(Decisions 96%, Marking 99%)* | `14–50` **(36)** | `2–50` **(48)** | Stretches mental separation (`1.35x - 35`, FM 20 anchor) so high-IQ players stand out despite roll noise |
| **Physical** *(Pace, Acceleration, Jumping)* | `0.90x + 10` *(Jumping exempt)* | **1%–10%** *(Pace 0.6%, Jumping 0%)* | `7–50` **(43)** | `11–47` **(36)** | Mildly tones down Pace/Accel (`0.85x + 9`, FM 12 anchor); blends Heading and Bravery into Jumping |

![FM27 Engine Tuner inspecting #33 Decisions (96% dice roll)](assets/docs/gui-mental-dice-en.png)
*`#33 Decisions` is the most frequently read attribute in the match engine (482 checks, **96% random dice roll**). `Balanced` opens its effective span from `14–50` (36) to `2–50` (48) while keeping FM 20 anchored at 50.*

![FM27 Engine Tuner inspecting #53 Pace (99.4% deterministic)](assets/docs/gui-physical-pace-en.png)
*`#53 Pace` runs **99.4% deterministically**, so every point shows up consistently. `Balanced` applies a mild `0.85x + 9` curve around FM 12 so quick players stay dangerous without running over everyone. If you want speed untouched, switch to `Vanilla Pace`.*

### End-to-end engine output across FM 1–20

Values below show exact FM 27.2.0 two-stage main-curve outputs (excluding temporary morale or fatigue modifiers) as `Vanilla → Balanced (Gentle 50%)`:

| Rating (FM 1–20) | Technical (`0.60x+40`) | Vision & Composure (`0.70x+30`) | Mental (`0.75x+25`) | Pace & Acceleration (`0.90x+10`) |
|---:|:---:|:---:|:---:|:---:|
| **FM 1** | `22` → **`3`** *(13)* | `17` → **`2`** *(10)* | `14` → **`2`** *(8)* | `7` → **`11`** *(9)* |
| **FM 5** | `28` → **`13`** *(20)* | `24` → **`12`** *(18)* | `22` → **`13`** *(17)* | `16` → **`19`** *(18)* |
| **FM 10** | `35` → **`25`** *(30)* | `33` → **`25`** *(29)* | `31` → **`25`** *(28)* | `28` → **`28`** *(28)* |
| **FM 12** | `38` → **`30`** *(34)* | `36` → **`30`** *(33)* | `35` → **`30`** *(32)* | `32` → **`32`** *(32, anchor)* |
| **FM 16** | `44` → **`40`** *(42)* | `43` → **`40`** *(42)* | `43` → **`40`** *(41)* | `41` → **`40`** *(40)* |
| **FM 18** | `47` → **`45`** *(46)* | `47` → **`45`** *(46)* | `46` → **`45`** *(46)* | `46` → **`44`** *(45)* |
| **FM 20** | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`47`** *(49)* |
| **Span (`20 − 1`)** | `28` → **`47`** *(37)* | `33` → **`48`** *(40)* | `36` → **`48`** *(42)* | `43` → **`36`** *(40)* |

`Vanilla Pace` leaves Pace and Acceleration completely vanilla (`7–50`, span `43`) while keeping the rest of `Balanced`. `Mod Off` empties `levers.cfg` so the engine runs unmodded without uninstalling anything.

---

## What's in the tool

The Windows and macOS desktop apps share `fm27-tuner-core` with their in-game native hooks. The Windows files are `fm27-engine-tuner.exe` and `fm27_engine_hook.dll`. The macOS files are `fm27-engine-tuner-macos-arm64` and `libfm27_engine_hook.dylib`.

- **Four built-in FM 27.2.0 presets**: `Balanced` aligns Technical, Vision/Composure, and Mental onto the same clean scale (`FM 10 → 25`, `12 → 30`, `16 → 40`, `18 → 45`, `20 → 50`) with 13 normalized (`1.000`) cross-attribute mixes. `Gentle 50%` cuts the adjustment in half, `Vanilla Pace` leaves speed alone, and `Mod Off` clears `levers.cfg`.
- **Opt-in `Watched Only` Match Scope (`scope watched_only`)**: toggle the topbar **Watched Only** pill (or the switch in the Deploy dialog) to keep background unwatched Full Detail AI vs AI matches, pre-kickoff Instant Result, and Holiday sims 100% vanilla while remapping only live matches you enter to watch (including scheduled spectated AI vs AI). Default remains `All Full Matches` for full backward compatibility.

![FM27 Engine Tuner Deploy dialog with Match Scope Watched Only](assets/docs/gui-deploy-scope-en.png)
*The **Watched Only** toggle in the top bar and inside the **Deploy to FM27** confirmation dialog lets you keep background Full Detail AI vs AI matches 100% vanilla while tuning only the matches you watch.*

- **Match-to-match hot-reload & safety check**: the native hook checks `levers.cfg` timestamps between matches, so re-deploying while FM27 is running (including toggling `Mod Off`) takes effect on the very next match. Half-written or invalid files are ignored without breaking the active rules. Before remapping, the hook also verifies the player attribute block layout and safely turns itself off if a future game patch shifts things around. *(Custom rules on `#55 Leadership` only apply to live in-match checks; the pre-match cached tier stays vanilla.)*
- **54 attributes, 17 formulas, 16 glossary entries**: position slots stay locked out of editing, while all 54 player attributes can be inspected with live curves, steady vs. dice-roll breakdowns, 17 plain-language match formulas, and hoverable glossary tooltips. You can also import `levers.cfg`, `.zip` archives, `.rfpreset.json` files, or pasted config text.
- **Five languages with Windows auto-detect**: ships with **English**, **繁體中文**, **简体中文**, **한국어**, and **日本語**. First launch picks up your Windows display language automatically, with **System Default (Auto)** at the top of the switcher.
- **UI zoom and window auto-scale**: click the **`Aa 100%`** pill in the bottom bar (or press **`Ctrl +` / `Ctrl −` / `Ctrl 0`**, or **`Ctrl + Scroll Wheel`**) to step manual zoom between `90%` and `150%` or toggle auto-scaling with window size. Scaling uses logical viewport pixels so it never stacks on top of Windows DPI, keeps a `1200 × 740` minimum canvas guard so layouts don't clip, and remembers your preferred zoom when a smaller window temporarily caps it.

![FM27 Engine Tuner UI Scale popover open above status bar](assets/docs/gui-zoom-popover-en.png)
*The `Aa` zoom popover above the bottom status bar, showing manual zoom steps, shortcut hints, the window auto-scale toggle, and the live scale breakdown.*

- **Clean deployment**: finds FM27 in Steam and installs the plugin in the platform's BepInEx folder. Windows uses `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. macOS uses `<FM27_GAME_DIR>/FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/`.

---

## Install & how to tell it's working

You'll need **BepInEx 6 (IL2CPP x64)** installed in your `<FM27_GAME_DIR>` folder first.

### Using the desktop app (recommended)

1. Open **`fm27-engine-tuner.exe`** and pick a preset (`Balanced`, `Gentle 50%`, `Vanilla Pace`, `Mod Off`) or dial in your own curves and mixes.
2. Click **Deploy to FM27**. If you have any other match-engine-modifying mod installed under `BepInEx\plugins\`, remove it first to avoid conflicts.
3. Launch or restart FM27 once so BepInEx loads the plugin. After that, any time you tweak values and click **Deploy to FM27**, the new `levers.cfg` loads automatically on the next match.

### Using the standalone ZIP

Extract **`FM27EngineTuner-v2.2.0-win64.zip`** into `<FM27_GAME_DIR>` so the files sit in `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. You can edit `levers.cfg` in any text editor (or empty/delete it to turn remapping off).

### Checking `FM27EngineTuner.log`

After playing a match, open `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\FM27EngineTuner.log`. Healthy runs show:

- `Hook installed`: the native hook loaded on startup and hot-reload is active.
- `Players remapped`: players were processed on match entry, along with the active channel, rule counts, and match scope.
- `Players skipped by scope=watched_only`: when **Watched Only** is enabled, background Full Detail AI vs AI matches were skipped and kept 100% vanilla.
- `Hot-reloaded levers.cfg`: a config you deployed while the game was open got picked up on the next match.

| What you see | What it means and what to do |
|---|---|
| `Mod Off` *(0 active rules)* | `levers.cfg` is empty or missing. Deploy `Balanced` (or another preset) and start your next match. |
| `Hook inactive` | The hook didn't activate at startup. Check the reason on that line and verify you have BepInEx 6 (IL2CPP x64) on a supported FM27 build. |
| `Attribute block layout mismatch` | The safety guard caught a layout change from a game update and disabled remapping to avoid a crash. Check for a newer release. |
| No `FM27EngineTuner.log` file at all | BepInEx didn't load `FM27EngineTuner.dll`. Check `<FM27_GAME_DIR>\BepInEx\LogOutput.log` to see if BepInEx 6 IL2CPP started properly. |

---

## FAQ

**Does this touch my save files?**
No. Remapping only happens in memory when a match loads. Switch to `Mod Off` or delete `levers.cfg` at any time and your save is right back to vanilla FM27.

**What happens after an FM27 update?**
Before touching any match data, the native hook checks that the attribute block layout still looks right. If a patch moves things around, it stops remapping and writes a clear error to `FM27EngineTuner.log` instead of crashing.

**Why do the v2.1.0 presets stop at 100 in FM 27.2.0?**
Because FM 27.2.0 clamps non-foot attributes to `<= 100` before Stage 1 compression. Pushing numbers past 100 just makes FM 16–20 players tie at the ceiling. Anchoring FM 20 at `100` and stretching downward into the unclamped negative range keeps every rating from 1 to 20 separated.

**How does hot-reload between matches work?**
Before each match starts, the hook checks whether `levers.cfg` has a newer timestamp on disk. If it does, the new rules load automatically, including switching to or from `Mod Off`. Broken or mid-write files are ignored while keeping the last valid setup active.

---

## Repository structure

```text
fm27-engine-tuner/
├── Cargo.toml                         # 3-member Cargo workspace
├── LICENSE                            # MIT License + trademark disclaimer
├── README.md                          # English README (default)
├── docs/
│   ├── README.zh-TW.md                # Traditional Chinese
│   ├── README.zh-CN.md                # Simplified Chinese
│   ├── README.ko.md                   # Korean
│   └── README.ja.md                   # Japanese
├── crates/
│   ├── core/                          # fm27-tuner-core: parser, simulator, 4 built-in presets (std-only)
│   ├── native-hook/                   # fm27-engine-hook (cdylib -> platform library)
│   └── gui/                           # fm27-engine-tuner (GPUI desktop workbench & deployer)
├── plugin/                            # .NET 6 C# BepInEx 6 (IL2CPP) loader (-> FM27EngineTuner.dll)
├── assets/
│   ├── docs/                          # GUI screenshots used in documentation
│   └── icons/                         # Windows app icon resources (app.ico / app.rc)
├── scripts/
│   ├── build-release.ps1              # Windows release build and package
│   └── build-release-macos.sh         # Apple Silicon release build and package
└── .github/
    └── workflows/
        └── release.yml                # GitHub Actions CI & release workflow
```

## Local data paths

- Windows app data: `%APPDATA%\FM27EngineTuner\`
- macOS app data: `~/Library/Application Support/FM27EngineTuner/`
- Windows plugin: `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`
- macOS plugin: `<FM27_GAME_DIR>/FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/`

## macOS on Apple Silicon

The macOS build targets Apple Silicon. The app finds FM27 in Steam and deploys to `FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/` when the `FM27-BepInEx` launcher package is installed.

Build on an Apple Silicon Mac with Rust and .NET 6 or newer. A local game install is not required:

```sh
./scripts/build-release-macos.sh [VERSION]
```

The optional version overrides the package version. The output includes the GPUI app and a plugin ZIP with a macOS native library. Install the ZIP contents into `FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/`.

The macOS hook scans the loaded `game_plugin` Mach-O image for Itanium RTTI. It installs only when it finds one unambiguous `GAME_MATCH_BUILDER` vtable and validates the watched-match getter. The attribute layout guard disables remapping when observed values do not match FM27's expected ranges.

## Building the Windows release

Needs Windows x64 with:
- **Rust** 1.88+ (Edition 2024, `x86_64-pc-windows-msvc`)
- **Windows 10/11 SDK** (`rc.exe` for `assets/icons/app.ico`)
- **.NET 6+ SDK** (`.NET 8 SDK` recommended) for `plugin/FM27EngineTuner.Plugin.csproj`

Run the full test suite from pure source without any prebuilt DLLs:

```powershell
cargo test --workspace
```

Without `--features bundle-plugin`, the GUI compiles in `ConfigOnly` mode so cloning and testing works out of the box.

To build the full bundled release (`v2.2.0`):

```powershell
.\scripts\build-release.ps1
```

This PowerShell 5.1-compatible script compiles `FM27EngineTuner.dll` and `fm27_engine_hook.dll`, stages them in `target/plugin-stage/`, builds `fm27-engine-tuner.exe` with `--features bundle-plugin`, and writes the final outputs to `dist/`:
- `dist/fm27-engine-tuner.exe`
- `dist/FM27EngineTuner-v2.2.0-win64.zip`
- `dist/SHA256SUMS.txt`

## License & disclaimer

MIT License ([LICENSE](LICENSE)), `Copyright (c) 2026 FM27 Engine Tuner Contributors`.

> This is an independent, unofficial fan project and is not affiliated with, endorsed by, or sponsored by Sports Interactive Limited or SEGA. *Football Manager* is a trademark of Sports Interactive Limited / SEGA. This repository contains original source code only and includes no game files, game code, or game data.
