<#
.SYNOPSIS
    Builds FM27 Engine Tuner (C# BepInEx 6 loader, Rust x64 native hook, bundled GPUI workbench),
    packages the standalone Mod ZIP archive, and generates SHA-256 checksums.

.DESCRIPTION
    Compatible with Windows PowerShell 5.1 and PowerShell 7+.
    C# loader compilation tries `dotnet build` first whenever a .NET SDK is installed (100% CI
    parity) and automatically falls back to Visual Studio Roslyn `csc.exe` referencing an installed
    FM27 BepInEx 6 + .NET 6 runtime directory when no local .NET SDK is available.

    Outputs:
      - target/plugin-stage/FM27EngineTuner.dll
      - target/plugin-stage/FM27EngineTuner.Panel.dll
      - target/plugin-stage/fm27_engine_hook.dll
      - target/plugin-stage/levers.cfg
      - dist/fm27-engine-tuner.exe
      - dist/FM27EngineTuner-v<Version>-win64.zip
      - dist/SHA256SUMS.txt

.PARAMETER Version
    Release version string (with or without leading 'v'). Defaults to the version in
    crates/gui/Cargo.toml (fallback: 2.3.3).

.PARAMETER Fm27Dir
    Optional FM27 installation directory containing `BepInEx\core\` and `dotnet\` assemblies.
    Used only when no local .NET SDK is installed and Roslyn `csc.exe` fallback is triggered.
    If omitted, the script auto-detects FM27 from Steam Registry / libraries / common paths.
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$Fm27Dir = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

. ([System.IO.Path]::Combine($PSScriptRoot, "build-panel.ps1"))

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)][string]$Exe,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    Write-Host ">>> $Exe $($Arguments -join ' ')" -ForegroundColor Cyan
    & $Exe @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed with exit code ${LASTEXITCODE}: $Exe $($Arguments -join ' ')"
    }
}

function Assert-PeBinary {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Label
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Missing expected binary ($Label): $Path"
    }
    $item = Get-Item -LiteralPath $Path
    if ($item.Length -le 0) {
        throw "Binary is 0 bytes ($Label): $Path"
    }
    $header = New-Object byte[] 2
    $fs = [System.IO.File]::OpenRead($Path)
    try {
        $read = $fs.Read($header, 0, 2)
    } finally {
        $fs.Dispose()
    }
    if ($read -ne 2 -or $header[0] -ne [byte][char]'M' -or $header[1] -ne [byte][char]'Z') {
        throw "File does not have a valid PE (MZ) header ($Label): $Path"
    }
}

function Assert-NoPrivatePathLeak {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Label,
        [string[]]$ExtraNeedles = @()
    )
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $latin1 = [System.Text.Encoding]::GetEncoding(28591)
    $asciiText = $latin1.GetString($bytes)
    $utf8Text = [System.Text.Encoding]::UTF8.GetString($bytes)
    $evenLen = $bytes.Length - ($bytes.Length % 2)
    $utf16Even = if ($evenLen -ge 2) { [System.Text.Encoding]::Unicode.GetString($bytes, 0, $evenLen) } else { "" }
    $oddLen = if ($bytes.Length -gt 2) { ($bytes.Length - 1) - (($bytes.Length - 1) % 2) } else { 0 }
    $utf16Odd = if ($oddLen -ge 2) { [System.Text.Encoding]::Unicode.GetString($bytes, 1, $oddLen) } else { "" }

    $needles = New-Object System.Collections.Generic.List[string]
    if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) {
        $needles.Add($env:USERPROFILE)
        $needles.Add($env:USERPROFILE.Replace('\', '/'))
    }
    foreach ($extra in $ExtraNeedles) {
        if (-not [string]::IsNullOrWhiteSpace($extra)) {
            $needles.Add($extra)
            $needles.Add($extra.Replace('\', '/'))
        }
    }
    $needles.Add("C:\Users\")
    $needles.Add("C:/Users/")

    foreach ($needle in ($needles | Select-Object -Unique)) {
        if ([string]::IsNullOrWhiteSpace($needle)) {
            continue
        }
        if ($asciiText.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0 -or
            $utf8Text.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "Privacy hygiene check FAILED ($Label): found ASCII/UTF-8 path leak matching '$needle' in $Path"
        }
        if ($utf16Even.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0 -or
            $utf16Odd.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "Privacy hygiene check FAILED ($Label): found UTF-16LE path leak matching '$needle' in $Path"
        }
    }
}

function Assert-VersionsMatch {
    param(
        [Parameter(Mandatory = $true)][string]$RepoRoot,
        [Parameter(Mandatory = $true)][string]$ExpectedVersion
    )
    $cargoFiles = @(
        [System.IO.Path]::Combine($RepoRoot, "crates", "core", "Cargo.toml"),
        [System.IO.Path]::Combine($RepoRoot, "crates", "native-hook", "Cargo.toml"),
        [System.IO.Path]::Combine($RepoRoot, "crates", "sandbox", "Cargo.toml"),
        [System.IO.Path]::Combine($RepoRoot, "crates", "stage3d", "Cargo.toml"),
        [System.IO.Path]::Combine($RepoRoot, "crates", "gui", "Cargo.toml")
    )
    foreach ($toml in $cargoFiles) {
        $m = Select-String -Path $toml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
        if ($null -eq $m) {
            throw "Could not read crate version from $toml"
        }
        $found = $m.Matches[0].Groups[1].Value
        if ($found -ne $ExpectedVersion) {
            throw "Version mismatch: -Version '$ExpectedVersion' does not match $toml ('$found'). Bump crate versions before tagging."
        }
    }
    foreach ($csPath in @(
        [System.IO.Path]::Combine($RepoRoot, "plugin", "Plugin.cs"),
        [System.IO.Path]::Combine($RepoRoot, "plugin-panel", "PanelPlugin.cs")
    )) {
        $pm = Select-String -Path $csPath -Pattern 'PluginVersion\s*=\s*"([^"]+)"' | Select-Object -First 1
        if ($null -eq $pm) {
            throw "Could not read PluginVersion from $csPath"
        }
        $csVer = $pm.Matches[0].Groups[1].Value
        if ($csVer -ne $ExpectedVersion) {
            throw "Version mismatch: -Version '$ExpectedVersion' does not match $csPath PluginVersion ('$csVer')."
        }
    }
    foreach ($csproj in @(
        [System.IO.Path]::Combine($RepoRoot, "plugin", "FM27EngineTuner.Plugin.csproj"),
        [System.IO.Path]::Combine($RepoRoot, "plugin-panel", "FM27EngineTuner.Panel.csproj")
    )) {
        $cm = Select-String -Path $csproj -Pattern '<Version>([^<]+)</Version>' | Select-Object -First 1
        if ($null -eq $cm) {
            throw "Could not read <Version> from $csproj"
        }
        $projVer = $cm.Matches[0].Groups[1].Value
        if ($projVer -ne $ExpectedVersion) {
            throw "Version mismatch: -Version '$ExpectedVersion' does not match $csproj <Version> ('$projVer')."
        }
    }
}

function Test-ValidFm27BepInExDir {
    param(
        [Parameter(Mandatory = $true)][string]$Dir
    )
    if ([string]::IsNullOrWhiteSpace($Dir)) {
        return $false
    }
    if (-not (Test-Path -LiteralPath $Dir -PathType Container)) {
        return $false
    }
    $leaf = Split-Path -Leaf $Dir
    if ($leaf -match "editor") {
        return $false
    }
    foreach ($refPath in (Get-Fm27CscReferencePaths -GameDir $Dir)) {
        if (-not (Test-Path -LiteralPath $refPath -PathType Leaf)) {
            return $false
        }
    }
    return $true
}

function Find-Fm27BepInExDir {
    param(
        [string]$ExplicitDir = ""
    )
    if (-not [string]::IsNullOrWhiteSpace($ExplicitDir)) {
        if (Test-ValidFm27BepInExDir -Dir $ExplicitDir) {
            return (Resolve-Path -LiteralPath $ExplicitDir).Path
        }
        $missing = @()
        foreach ($refPath in (Get-Fm27CscReferencePaths -GameDir $ExplicitDir)) {
            if (-not (Test-Path -LiteralPath $refPath -PathType Leaf)) {
                $missing += $refPath
            }
        }
        throw "Provided -Fm27Dir '$ExplicitDir' is missing required BepInEx/dotnet reference assemblies: $($missing -join ', ')"
    }

    $candidates = New-Object System.Collections.Generic.List[string]

    # 1. Steam Uninstall Registry for FM27 (AppID 4530370)
    $uninstallKeys = @(
        "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 4530370",
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 4530370"
    )
    foreach ($key in $uninstallKeys) {
        if (Test-Path -LiteralPath $key) {
            $props = Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue
            if ($null -ne $props -and $null -ne $props.PSObject.Properties["InstallLocation"]) {
                $loc = [string]$props.InstallLocation
                if (-not [string]::IsNullOrWhiteSpace($loc)) {
                    $candidates.Add($loc)
                }
            }
        }
    }

    # 2. Steam libraryfolders.vdf + appmanifest_4530370.acf
    $steamRoots = New-Object System.Collections.Generic.List[string]
    $steamRegQueries = @(
        @{ Key = "HKCU:\Software\Valve\Steam"; Val = "SteamPath" },
        @{ Key = "HKLM:\SOFTWARE\WOW6432Node\Valve\Steam"; Val = "InstallPath" },
        @{ Key = "HKLM:\SOFTWARE\Valve\Steam"; Val = "InstallPath" }
    )
    foreach ($q in $steamRegQueries) {
        if (Test-Path -LiteralPath $q.Key) {
            $props = Get-ItemProperty -LiteralPath $q.Key -ErrorAction SilentlyContinue
            if ($null -ne $props -and $null -ne $props.PSObject.Properties[$q.Val]) {
                $raw = ([string]$props.$($q.Val)).Replace('/', '\')
                if (-not [string]::IsNullOrWhiteSpace($raw) -and (Test-Path -LiteralPath $raw -PathType Container)) {
                    $steamRoots.Add($raw)
                }
            }
        }
    }

    $steamLibs = New-Object System.Collections.Generic.List[string]
    foreach ($root in $steamRoots) {
        $steamLibs.Add($root)
        $vdf = [System.IO.Path]::Combine($root, "steamapps", "libraryfolders.vdf")
        if (Test-Path -LiteralPath $vdf -PathType Leaf) {
            $vdfText = [System.IO.File]::ReadAllText($vdf, [System.Text.Encoding]::UTF8)
            $libMatches = [System.Text.RegularExpressions.Regex]::Matches($vdfText, '"path"\s+"([^"]+)"')
            foreach ($m in $libMatches) {
                $libPath = $m.Groups[1].Value.Replace('\\', '\')
                if (Test-Path -LiteralPath $libPath -PathType Container) {
                    $steamLibs.Add($libPath)
                }
            }
        }
    }

    foreach ($lib in $steamLibs) {
        $acf = [System.IO.Path]::Combine($lib, "steamapps", "appmanifest_4530370.acf")
        if (Test-Path -LiteralPath $acf -PathType Leaf) {
            $acfText = [System.IO.File]::ReadAllText($acf, [System.Text.Encoding]::UTF8)
            $dirMatch = [System.Text.RegularExpressions.Regex]::Match($acfText, '"installdir"\s+"([^"]+)"')
            if ($dirMatch.Success) {
                $candidates.Add([System.IO.Path]::Combine($lib, "steamapps", "common", $dirMatch.Groups[1].Value))
            }
        }
        $candidates.Add([System.IO.Path]::Combine($lib, "steamapps", "common", "Football Manager 27"))
        $candidates.Add([System.IO.Path]::Combine($lib, "steamapps", "common", "Football Manager 2027"))
    }

    # 3. Common mounted drive library paths
    $commonRelPaths = @(
        "SteamLibrary\steamapps\common\Football Manager 27",
        "Steam\steamapps\common\Football Manager 27",
        "Program Files (x86)\Steam\steamapps\common\Football Manager 27",
        "Program Files\Steam\steamapps\common\Football Manager 27",
        "Program Files\Epic Games\FootballManager27",
        "XboxGames\Football Manager 27\Content"
    )
    foreach ($drive in (Get-PSDrive -PSProvider FileSystem)) {
        if (-not [string]::IsNullOrWhiteSpace($drive.Root) -and (Test-Path -LiteralPath $drive.Root -PathType Container)) {
            foreach ($rel in $commonRelPaths) {
                $candidates.Add((Join-Path $drive.Root $rel))
            }
        }
    }

    foreach ($cand in $candidates) {
        if (Test-ValidFm27BepInExDir -Dir $cand) {
            return (Resolve-Path -LiteralPath $cand).Path
        }
    }
    return $null
}

function Get-CoreRealismLeversCfg {
    param(
        [Parameter(Mandatory = $true)][string]$RepoRoot
    )
    $presetsRs = [System.IO.Path]::Combine($RepoRoot, "crates", "core", "src", "presets.rs")
    if (-not (Test-Path -LiteralPath $presetsRs -PathType Leaf)) {
        throw "Missing core presets source file: $presetsRs"
    }
    $src = [System.IO.File]::ReadAllText($presetsRs, [System.Text.Encoding]::UTF8)
    $match = [System.Text.RegularExpressions.Regex]::Match(
        $src,
        'pub\s+const\s+DEFAULT_REALISM_CFG\s*:\s*&str\s*=\s*r#"(?<cfg>[\s\S]*?)"#;'
    )
    if (-not $match.Success) {
        throw "Could not extract DEFAULT_REALISM_CFG from $presetsRs"
    }
    $cfg = $match.Groups["cfg"].Value -replace "`r`n", "`n"
    if ([string]::IsNullOrWhiteSpace($cfg) -or ($cfg -notmatch '(?m)^mix\s+') -or ($cfg -notmatch '(?m)^remap\s+')) {
        throw "Extracted DEFAULT_REALISM_CFG from $presetsRs appears empty or malformed."
    }
    if (-not $cfg.EndsWith("`n")) {
        $cfg += "`n"
    }
    return $cfg
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
$VersionExplicit = -not [string]::IsNullOrWhiteSpace($Version)

# Resolve Cargo target root (honors CARGO_TARGET_DIR when set)
if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    $TargetRoot = $env:CARGO_TARGET_DIR.Trim()
    if (-not [System.IO.Path]::IsPathRooted($TargetRoot)) {
        $TargetRoot = [System.IO.Path]::GetFullPath((Join-Path $RepoRoot $TargetRoot))
    }
} else {
    $TargetRoot = [System.IO.Path]::Combine($RepoRoot, "target")
}

# Resolve default version from crates/gui/Cargo.toml (fallback: 2.3.3)
if (-not $VersionExplicit) {
    $Version = "2.3.3"
    $guiCargo = [System.IO.Path]::Combine($RepoRoot, "crates", "gui", "Cargo.toml")
    $rootCargo = [System.IO.Path]::Combine($RepoRoot, "Cargo.toml")
    foreach ($toml in @($guiCargo, $rootCargo)) {
        if (Test-Path -LiteralPath $toml -PathType Leaf) {
            $match = Select-String -Path $toml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
            if ($null -ne $match) {
                $Version = $match.Matches[0].Groups[1].Value
                break
            }
        }
    }
}
$CleanVersion = $Version.Trim().TrimStart('v', 'V')
if ([string]::IsNullOrWhiteSpace($CleanVersion)) {
    throw "Invalid Version parameter: '$Version'"
}
Assert-VersionsMatch -RepoRoot $RepoRoot -ExpectedVersion $CleanVersion

if ($null -eq (Get-Command "cargo" -ErrorAction SilentlyContinue)) {
    throw "'cargo' not found on PATH. Install the Rust MSVC toolchain first."
}

$PrevRustflags = $env:RUSTFLAGS
$PrevEncodedRustflags = $env:CARGO_ENCODED_RUSTFLAGS
$PrevCargoTargetDir = $env:CARGO_TARGET_DIR
$PrevRequirePanel = $env:FM27_REQUIRE_PANEL_DLL
$ResolvedFm27Dir = $null

Push-Location $RepoRoot
try {
    # Ensure Cargo and build.rs share the exact resolved absolute target directory.
    $env:CARGO_TARGET_DIR = $TargetRoot

    # Remap local absolute build paths out of .rdata panic locations for public release hygiene.
    # rustc applies the LAST matching --remap-path-prefix rule, so place broader USERPROFILE first.
    $CargoHome = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_HOME)) { $env:CARGO_HOME.Trim() } else { Join-Path $env:USERPROFILE ".cargo" }
    $RustupHome = if (-not [string]::IsNullOrWhiteSpace($env:RUSTUP_HOME)) { $env:RUSTUP_HOME.Trim() } else { Join-Path $env:USERPROFILE ".rustup" }
    $flagTokens = New-Object System.Collections.Generic.List[string]
    if (-not [string]::IsNullOrWhiteSpace($PrevEncodedRustflags)) {
        foreach ($tok in ($PrevEncodedRustflags -split [char]0x1f)) {
            if (-not [string]::IsNullOrEmpty($tok)) { $flagTokens.Add($tok) }
        }
    } elseif (-not [string]::IsNullOrWhiteSpace($PrevRustflags)) {
        foreach ($tok in ($PrevRustflags -split '\s+')) {
            if (-not [string]::IsNullOrEmpty($tok)) { $flagTokens.Add($tok) }
        }
    }
    $remapPairs = @(
        @{ From = $env:USERPROFILE; To = "~" },
        @{ From = $CargoHome; To = ".cargo" },
        @{ From = $RustupHome; To = ".rustup" },
        @{ From = $RepoRoot; To = "." }
    )
    foreach ($pair in $remapPairs) {
        if (-not [string]::IsNullOrWhiteSpace($pair.From)) {
            $flagTokens.Add("--remap-path-prefix=$($pair.From)=$($pair.To)")
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = ($flagTokens.ToArray() -join [char]0x1f)

    $PluginDir = [System.IO.Path]::Combine($RepoRoot, "plugin")
    $PluginProj = [System.IO.Path]::Combine($PluginDir, "FM27EngineTuner.Plugin.csproj")
    $CSharpDll = [System.IO.Path]::Combine($PluginDir, "bin", "Release", "net6.0", "FM27EngineTuner.dll")
    $PanelDll = [System.IO.Path]::Combine($RepoRoot, "plugin-panel", "bin", "Release", "net6.0", "FM27EngineTuner.Panel.dll")

    $HasDotnetSdk = Test-HasDotnetSdk
    $ResolvedFm27Dir = Find-Fm27BepInExDir -ExplicitDir $Fm27Dir
    $CscExe = $null

    # 1. Build C# BepInEx 6 loader + daily-screen Hero Panel in Release (prefer dotnet SDK; fallback to VS Roslyn csc.exe)
    if ($HasDotnetSdk) {
        if (-not (Test-Path -LiteralPath $PluginProj -PathType Leaf)) {
            throw "C# plugin project not found: $PluginProj"
        }
        Write-Host "`n[1/6] Building C# BepInEx 6 loader via .NET SDK (FM27EngineTuner.dll)..." -ForegroundColor Green
        Invoke-Checked -Exe "dotnet" -Arguments @("build", $PluginProj, "-c", "Release")

        if (-not (Test-Path -LiteralPath $CSharpDll -PathType Leaf)) {
            $pluginReleaseRoot = [System.IO.Path]::Combine($PluginDir, "bin", "Release")
            $found = Get-ChildItem -Path $pluginReleaseRoot -Filter "FM27EngineTuner.dll" -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($null -ne $found) {
                $CSharpDll = $found.FullName
            }
        }
    } else {
        Write-Host "`n[1/6] No local .NET SDK found; falling back to VS Roslyn csc.exe (FM27EngineTuner.dll)..." -ForegroundColor Yellow
        $CscExe = Find-RoslynCsc
        if ([string]::IsNullOrWhiteSpace($CscExe)) {
            throw "Neither a .NET SDK nor Visual Studio Roslyn csc.exe was found. Install .NET 8 SDK (recommended) or VS 2022 Build Tools."
        }
        if ([string]::IsNullOrWhiteSpace($ResolvedFm27Dir)) {
            throw "No local .NET SDK is installed and FM27 with BepInEx 6 could not be auto-detected for csc.exe fallback. Install .NET 8 SDK or pass -Fm27Dir <path>."
        }
        Write-Host "    Using Roslyn compiler: $CscExe" -ForegroundColor DarkGray
        Write-Host "    Using FM27 references: $ResolvedFm27Dir" -ForegroundColor DarkGray
        $loaderRefs = Get-Fm27CscReferencePaths -GameDir $ResolvedFm27Dir
        Invoke-RoslynLibraryBuild -CscExe $CscExe -RepoRoot $RepoRoot -GameDir $ResolvedFm27Dir -SourceDir $PluginDir -OutDll $CSharpDll -RefPaths $loaderRefs
    }
    Assert-PeBinary -Path $CSharpDll -Label "FM27EngineTuner.dll"

    $PanelBuilt = Build-OptionalHeroPanelDll -RepoRoot $RepoRoot -GameDir $ResolvedFm27Dir -HasDotnetSdk $HasDotnetSdk -CscExe $CscExe -OutDll $PanelDll

    # 2. Build Rust x64 native hook DLL in Release
    Write-Host "`n[2/6] Building Rust x64 native hook (fm27_engine_hook.dll)..." -ForegroundColor Green
    Invoke-Checked -Exe "cargo" -Arguments @("build", "-p", "fm27-engine-hook", "--release")

    $NativeDll = [System.IO.Path]::Combine($TargetRoot, "release", "fm27_engine_hook.dll")
    Assert-PeBinary -Path $NativeDll -Label "fm27_engine_hook.dll"

    # 3. Stage plugin DLLs into <target>/plugin-stage/
    Write-Host "`n[3/6] Staging plugin DLLs into $TargetRoot\plugin-stage\..." -ForegroundColor Green
    $StageDir = [System.IO.Path]::Combine($TargetRoot, "plugin-stage")
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

    $StagedCSharpDll = [System.IO.Path]::Combine($StageDir, "FM27EngineTuner.dll")
    $StagedPanelDll = [System.IO.Path]::Combine($StageDir, "FM27EngineTuner.Panel.dll")
    $StagedNativeDll = [System.IO.Path]::Combine($StageDir, "fm27_engine_hook.dll")
    Copy-Item -Force -LiteralPath $CSharpDll -Destination $StagedCSharpDll
    Copy-Item -Force -LiteralPath $NativeDll -Destination $StagedNativeDll
    Assert-PeBinary -Path $StagedCSharpDll -Label "staged FM27EngineTuner.dll"
    Assert-PeBinary -Path $StagedNativeDll -Label "staged fm27_engine_hook.dll"
    if ($PanelBuilt) {
        Copy-Item -Force -LiteralPath $PanelDll -Destination $StagedPanelDll
        Assert-PeBinary -Path $StagedPanelDll -Label "staged FM27EngineTuner.Panel.dll"
        $env:FM27_REQUIRE_PANEL_DLL = "1"
    } elseif (Test-Path -LiteralPath $StagedPanelDll) {
        Remove-Item -Force -LiteralPath $StagedPanelDll
    }

    # 4. Build GPUI GUI workbench with bundled open-source DLLs
    Write-Host "`n[4/6] Building bundled GPUI workbench (fm27-engine-tuner.exe)..." -ForegroundColor Green
    Invoke-Checked -Exe "cargo" -Arguments @("build", "-p", "fm27-engine-tuner", "--release", "--features", "bundle-plugin")

    $GuiExeSrc = [System.IO.Path]::Combine($TargetRoot, "release", "fm27-engine-tuner.exe")
    Assert-PeBinary -Path $GuiExeSrc -Label "fm27-engine-tuner.exe"

    # 5. Copy EXE to dist/ and package standalone mod ZIP
    Write-Host "`n[5/6] Packaging dist/ artifacts..." -ForegroundColor Green
    $DistDir = [System.IO.Path]::Combine($RepoRoot, "dist")
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    $GuiExeDist = [System.IO.Path]::Combine($DistDir, "fm27-engine-tuner.exe")
    Copy-Item -Force -LiteralPath $GuiExeSrc -Destination $GuiExeDist
    Assert-PeBinary -Path $GuiExeDist -Label "dist/fm27-engine-tuner.exe"

    # Verify zero local build-user or FM27 path leaks across all shipped binaries
    $ExtraPrivacyNeedles = @()
    if (-not [string]::IsNullOrWhiteSpace($ResolvedFm27Dir)) {
        $ExtraPrivacyNeedles += $ResolvedFm27Dir
    }
    Assert-NoPrivatePathLeak -Path $GuiExeDist -Label "dist/fm27-engine-tuner.exe" -ExtraNeedles $ExtraPrivacyNeedles
    Assert-NoPrivatePathLeak -Path $StagedNativeDll -Label "staged fm27_engine_hook.dll" -ExtraNeedles $ExtraPrivacyNeedles
    Assert-NoPrivatePathLeak -Path $StagedCSharpDll -Label "staged FM27EngineTuner.dll" -ExtraNeedles $ExtraPrivacyNeedles
    if ($PanelBuilt) {
        Assert-NoPrivatePathLeak -Path $StagedPanelDll -Label "staged FM27EngineTuner.Panel.dll" -ExtraNeedles $ExtraPrivacyNeedles
    }

    # Extract canonical Realism levers.cfg verbatim from crates/core/src/presets.rs (UTF-8 without BOM, LF)
    $Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $StagedLeversCfg = [System.IO.Path]::Combine($StageDir, "levers.cfg")
    $LeversContent = Get-CoreRealismLeversCfg -RepoRoot $RepoRoot
    [System.IO.File]::WriteAllText($StagedLeversCfg, $LeversContent, $Utf8NoBom)

    $ReadmePath = [System.IO.Path]::Combine($RepoRoot, "README.md")
    $LicensePath = [System.IO.Path]::Combine($RepoRoot, "LICENSE")
    if (-not (Test-Path -LiteralPath $ReadmePath -PathType Leaf)) {
        throw "Missing README.md at $ReadmePath"
    }
    if (-not (Test-Path -LiteralPath $LicensePath -PathType Leaf)) {
        throw "Missing LICENSE at $LicensePath"
    }

    $ZipName = "FM27EngineTuner-v$CleanVersion-win64.zip"
    $ZipPath = [System.IO.Path]::Combine($DistDir, $ZipName)
    if (Test-Path -LiteralPath $ZipPath) {
        Remove-Item -Force -LiteralPath $ZipPath
    }

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem

    $ZipEntries = New-Object System.Collections.Generic.List[hashtable]
    $ZipEntries.Add(@{ Source = $StagedCSharpDll; Entry = "BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.dll" })
    if ($PanelBuilt) {
        $ZipEntries.Add(@{ Source = $StagedPanelDll; Entry = "BepInEx/plugins/FM27EngineTuner/FM27EngineTuner.Panel.dll" })
    }
    $ZipEntries.Add(@{ Source = $StagedNativeDll; Entry = "BepInEx/plugins/FM27EngineTuner/fm27_engine_hook.dll" })
    $ZipEntries.Add(@{ Source = $StagedLeversCfg; Entry = "BepInEx/plugins/FM27EngineTuner/levers.cfg" })
    $ZipEntries.Add(@{ Source = $ReadmePath;      Entry = "README.md" })
    $ZipEntries.Add(@{ Source = $LicensePath;     Entry = "LICENSE" })

    $archive = [System.IO.Compression.ZipFile]::Open($ZipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($spec in $ZipEntries) {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive,
                $spec.Source,
                $spec.Entry,
                [System.IO.Compression.CompressionLevel]::Optimal
            )
        }
    } finally {
        $archive.Dispose()
    }

    # Verify ZIP archive entries immediately
    $verifyArchive = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        $entryMap = @{}
        foreach ($e in $verifyArchive.Entries) {
            $entryMap[$e.FullName] = $e.Length
        }
        foreach ($spec in $ZipEntries) {
            if (-not $entryMap.ContainsKey($spec.Entry) -or $entryMap[$spec.Entry] -le 0) {
                throw "ZIP verification failed: entry '$($spec.Entry)' missing or empty in $ZipPath"
            }
        }
    } finally {
        $verifyArchive.Dispose()
    }

    # 6. Generate dist/SHA256SUMS.txt
    Write-Host "`n[6/6] Generating dist/SHA256SUMS.txt..." -ForegroundColor Green
    $ArtifactsToHash = @("fm27-engine-tuner.exe", $ZipName)
    $HashLines = New-Object System.Collections.Generic.List[string]
    foreach ($name in $ArtifactsToHash) {
        $fullPath = [System.IO.Path]::Combine($DistDir, $name)
        $hash = (Get-FileHash -LiteralPath $fullPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $HashLines.Add("$hash  $name")
    }
    $SumsPath = [System.IO.Path]::Combine($DistDir, "SHA256SUMS.txt")
    $SumsText = ($HashLines -join "`n") + "`n"
    [System.IO.File]::WriteAllText($SumsPath, $SumsText, $Utf8NoBom)

    Write-Host "`nRelease build completed successfully:" -ForegroundColor Green
    Write-Host "  - $GuiExeDist"
    Write-Host "  - $ZipPath"
    Write-Host "  - $SumsPath"
    Write-Host "`nSHA-256 checksums:" -ForegroundColor Cyan
    foreach ($line in $HashLines) {
        Write-Host "  $line"
    }
} finally {
    if ($null -eq $PrevRustflags) {
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    } else {
        $env:RUSTFLAGS = $PrevRustflags
    }
    if ($null -eq $PrevEncodedRustflags) {
        Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    } else {
        $env:CARGO_ENCODED_RUSTFLAGS = $PrevEncodedRustflags
    }
    if ($null -eq $PrevCargoTargetDir) {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    } else {
        $env:CARGO_TARGET_DIR = $PrevCargoTargetDir
    }
    if ($null -eq $PrevRequirePanel) {
        Remove-Item Env:FM27_REQUIRE_PANEL_DLL -ErrorAction SilentlyContinue
    } else {
        $env:FM27_REQUIRE_PANEL_DLL = $PrevRequirePanel
    }
    Pop-Location
}
