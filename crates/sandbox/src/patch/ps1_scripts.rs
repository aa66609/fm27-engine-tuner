//! Self-contained zero-Node PowerShell 5.1+ scripts for `sianim_patches/` ZIP bundles.

const PS1_COMMON_HELPERS: &str = r#"Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Get-BytesSha256([byte[]]$Data) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($Data)).Replace("-", "").ToLowerInvariant())
    } finally {
        $sha.Dispose()
    }
}

function Get-PropValue($Obj, [string]$Key, [string]$Ctx) {
    if ($null -eq $Obj) { throw "Missing object for $Ctx ($Key)." }
    $prop = $Obj.PSObject.Properties[$Key]
    if ($null -eq $prop) { throw "Missing property '$Key' in $Ctx." }
    return $prop.Value
}

function Test-MatchesAllAfter([byte[]]$Buf, [object[]]$Patches) {
    if ($Patches.Count -eq 0) { return $false }
    foreach ($p in $Patches) {
        $off = [int]$p.offset
        if ($off -lt 0 -or $off -ge $Buf.Length) { return $false }
        if ($Buf[$off] -ne [byte]$p.after) { return $false }
    }
    return $true
}

function Test-PackKnownPatched([byte[]]$LiveBytes, [string]$ExpectedSha, [object[]]$KnownClips) {
    $probe = New-Object byte[] $LiveBytes.Length
    [Array]::Copy($LiveBytes, $probe, $LiveBytes.Length)
    $matched = $false
    foreach ($spec in $KnownClips) {
        $alt = @($spec.alt_patches)
        $def = @($spec.default_patches)
        $chosen = $null
        if (Test-MatchesAllAfter $probe $alt) { $chosen = $alt }
        elseif (Test-MatchesAllAfter $probe $def) { $chosen = $def }
        if ($null -ne $chosen) {
            foreach ($p in $chosen) { $probe[[int]$p.offset] = [byte]$p.before }
            $matched = $true
        }
    }
    return ($matched -and ((Get-BytesSha256 $probe) -eq $ExpectedSha))
}

function Assert-VanillaSchemaFile([string]$Path, [string]$FileName, $VanillaSpec) {
    if (-not (Test-Path -LiteralPath $Path)) { throw "Missing schema file: $Path" }
    $obj = Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
    $expThresh = [double](Get-PropValue $VanillaSpec "fallback_cost_threshold" "vanilla_schemas")
    $gotThresh = [double](Get-PropValue $obj "fallback_cost_threshold" $FileName)
    if ([Math]::Abs($gotThresh - $expThresh) -gt 1e-9) {
        throw "Schema $FileName is not vanilla (fallback_cost_threshold=$gotThresh, expected=$expThresh)."
    }
    $feats = @(Get-PropValue $obj "features" $FileName)
    $expNames = @(Get-PropValue $VanillaSpec "feature_names" "vanilla_schemas")
    $expWeights = @(Get-PropValue (Get-PropValue $VanillaSpec "weights" "vanilla_schemas") $FileName "vanilla_schemas.weights")
    if ($feats.Count -ne $expNames.Count -or $feats.Count -ne $expWeights.Count) {
        throw "Schema $FileName feature count mismatch ($($feats.Count) != $($expNames.Count))."
    }
    for ($i = 0; $i -lt $feats.Count; $i++) {
        $fname = [string](Get-PropValue $feats[$i] "name" "$FileName[$i]")
        $fweight = [double](Get-PropValue $feats[$i] "weight" "$FileName[$i]")
        if ($fname -ne [string]$expNames[$i] -or [Math]::Abs($fweight - [double]$expWeights[$i]) -gt 1e-9) {
            throw "Schema $FileName feature[$i] is modified (non-vanilla)."
        }
    }
}

function Assert-ValidBackup([string]$BackupDir, [string[]]$SchemaNames, [string]$ExpectedSha, [int64]$ExpectedSize, $VanillaSpec) {
    $bakPack = Join-Path $BackupDir "pack.cat"
    $bakManPath = Join-Path $BackupDir "manifest.json"
    if (-not (Test-Path -LiteralPath $bakPack)) { throw "Backup pack.cat missing: $bakPack" }
    $bakInfo = Get-Item -LiteralPath $bakPack
    $bakSha = (Get-FileHash -LiteralPath $bakPack -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($bakInfo.Length -ne $ExpectedSize -or $bakSha -ne $ExpectedSha) {
        throw "Backup pack.cat failed SHA-256 verification ($bakSha != $ExpectedSha). Aborted."
    }
    if (-not (Test-Path -LiteralPath $bakManPath)) { throw "Backup manifest.json missing: $bakManPath" }
    $bakMan = Get-Content -LiteralPath $bakManPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ([string](Get-PropValue $bakMan "pack_sha256" "backup manifest") -ne $ExpectedSha -or
        [int64](Get-PropValue $bakMan "pack_size" "backup manifest") -ne $ExpectedSize) {
        throw "Backup manifest.json fingerprint mismatch. Aborted."
    }
    $schemaHashes = Get-PropValue $bakMan "schema_sha256" "backup manifest"
    foreach ($sn in $SchemaNames) {
        $bp = Join-Path $BackupDir $sn
        Assert-VanillaSchemaFile $bp $sn $VanillaSpec
        $actualSha = (Get-FileHash -LiteralPath $bp -Algorithm SHA256).Hash.ToLowerInvariant()
        $expSchemaSha = [string](Get-PropValue $schemaHashes $sn "backup manifest.schema_sha256")
        if ($actualSha -ne $expSchemaSha) { throw "Backup schema $sn SHA-256 mismatch." }
    }
}

function Invoke-RollbackOps($Committed, $AllOps) {
    for ($i = $Committed.Count - 1; $i -ge 0; $i--) {
        $c = $Committed[$i]
        if ($c.HadOrig -and (Test-Path -LiteralPath $c.Rec)) {
            Move-Item -LiteralPath $c.Rec -Destination $c.Dst -Force
        } elseif ((-not $c.HadOrig) -and (Test-Path -LiteralPath $c.Dst)) {
            Remove-Item -LiteralPath $c.Dst -Force
        }
    }
    foreach ($op in $AllOps) {
        if (Test-Path -LiteralPath $op.Tmp) { Remove-Item -LiteralPath $op.Tmp -Force -ErrorAction SilentlyContinue }
        if (Test-Path -LiteralPath $op.Rec) { Remove-Item -LiteralPath $op.Rec -Force -ErrorAction SilentlyContinue }
    }
}
"#;

const APPLY_HEADER: &str = r#"param(
    [string]$Fm27Dir = "C:\Program Files (x86)\Steam\steamapps\common\Football Manager 27",
    [switch]$DryRun
)
"#;

const APPLY_BODY: &str = r#"
$manifestPath = Join-Path $PSScriptRoot "pack_patch_manifest.json"
if (-not (Test-Path -LiteralPath $manifestPath)) { throw "Missing pack_patch_manifest.json next to script." }
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$root = [System.IO.Path]::GetFullPath($Fm27Dir)
$sianimDir = Join-Path $root "shared\data\sianim"
$packPath = Join-Path $sianimDir "animations\pack.cat"
$schemasDir = Join-Path $sianimDir "schemas"
$backupDir = Join-Path $root ($manifest.backup_subdir -replace "/", "\")
$backupPack = Join-Path $backupDir "pack.cat"
$backupManPath = Join-Path $backupDir "manifest.json"
$expectedSha = [string]$manifest.expected_pack_sha256
$expectedSize = [int64]$manifest.expected_pack_size
$schemaNames = @("kick_skill_basic.json", "kick_skill_flair.json", "kick_skill_rare.json")
$bytePatches = @($manifest.byte_patches)
$modSchemas = @($manifest.modified_schemas)
$knownClips = @($manifest.known_clip_patches)
$vanillaSpec = $manifest.vanilla_schemas

if (-not (Test-Path -LiteralPath $packPath)) { throw "pack.cat not found: $packPath" }
$liveInfo = Get-Item -LiteralPath $packPath
if ($liveInfo.Length -ne $expectedSize) {
    throw "pack.cat size mismatch: got $($liveInfo.Length), expected $expectedSize (FM27 $($manifest.fm27_version))."
}
$liveSha = (Get-FileHash -LiteralPath $packPath -Algorithm SHA256).Hash.ToLowerInvariant()
$liveBytes = [System.IO.File]::ReadAllBytes($packPath)
$isVanilla = ($liveSha -eq $expectedSha)
$isKnownPatched = $false
if (-not $isVanilla) { $isKnownPatched = Test-PackKnownPatched $liveBytes $expectedSha $knownClips }
if (-not $isVanilla -and -not $isKnownPatched) {
    throw "Unsupported pack.cat SHA-256 ($liveSha). Expected FM27 $($manifest.fm27_version) vanilla ($expectedSha). Aborted."
}

$anyBakFile = (Test-Path -LiteralPath $backupPack) -or (Test-Path -LiteralPath $backupManPath) -or
    (@($schemaNames | Where-Object { Test-Path -LiteralPath (Join-Path $backupDir $_) }).Count -gt 0)
if ($anyBakFile) {
    Assert-ValidBackup $backupDir $schemaNames $expectedSha $expectedSize $vanillaSpec
} else {
    if (-not $isVanilla) {
        throw "No vanilla backup exists and live pack.cat is already modified. Restore vanilla files first."
    }
    foreach ($sn in $schemaNames) {
        Assert-VanillaSchemaFile (Join-Path $schemasDir $sn) $sn $vanillaSpec
    }
}

foreach ($sn in $modSchemas) {
    $srcMod = Join-Path (Join-Path $PSScriptRoot "schemas") $sn
    if (-not (Test-Path -LiteralPath $srcMod)) { throw "Missing bundled schema: $srcMod" }
    $parsedMod = Get-Content -LiteralPath $srcMod -Raw -Encoding UTF8 | ConvertFrom-Json
    $null = Get-PropValue $parsedMod "fallback_cost_threshold" $sn
    if (@(Get-PropValue $parsedMod "features" $sn).Count -ne 16) { throw "Invalid bundled schema feature count: $sn" }
}

$baseBytes = $null
if ($anyBakFile) {
    $baseBytes = [System.IO.File]::ReadAllBytes($backupPack)
} else {
    $baseBytes = New-Object byte[] $liveBytes.Length
    [Array]::Copy($liveBytes, $baseBytes, $liveBytes.Length)
}
if ((Get-BytesSha256 $baseBytes) -ne $expectedSha) { throw "Vanilla baseline pack.cat SHA-256 check failed." }
foreach ($p in $bytePatches) {
    $off = [int]$p.offset
    $before = [byte]$p.before
    if ($baseBytes[$off] -ne $before) {
        throw "Byte mismatch at $($p.hex_offset): expected $before, got $($baseBytes[$off]). Aborted."
    }
    $baseBytes[$off] = [byte]$p.after
}

if ($DryRun) {
    Write-Output "DRY-RUN PASS: verified FM27 $($manifest.fm27_version), $($bytePatches.Count) byte patch(es), $($modSchemas.Count) schema(s)."
    exit 0
}

if (-not $anyBakFile) {
    New-Item -ItemType Directory -Path $backupDir -Force | Out-Null
    $bakNonce = [Guid]::NewGuid().ToString("N")
    $bakOps = New-Object System.Collections.Generic.List[object]
    $bakCommitted = New-Object System.Collections.Generic.List[object]
    try {
        $bakPackTmp = "$backupPack.fm27tmp.$bakNonce"
        Copy-Item -LiteralPath $packPath -Destination $bakPackTmp -Force
        $bakOps.Add([pscustomobject]@{ Dst = $backupPack; Tmp = $bakPackTmp; Rec = "$backupPack.fm27bak.$bakNonce"; HadOrig = $false })
        $schemaHashes = @{}
        foreach ($sn in $schemaNames) {
            $srcSchema = Join-Path $schemasDir $sn
            $dstBak = Join-Path $backupDir $sn
            $sTmp = "$dstBak.fm27tmp.$bakNonce"
            Copy-Item -LiteralPath $srcSchema -Destination $sTmp -Force
            $schemaHashes[$sn] = (Get-FileHash -LiteralPath $sTmp -Algorithm SHA256).Hash.ToLowerInvariant()
            $bakOps.Add([pscustomobject]@{ Dst = $dstBak; Tmp = $sTmp; Rec = "$dstBak.fm27bak.$bakNonce"; HadOrig = $false })
        }
        $manTmp = "$backupManPath.fm27tmp.$bakNonce"
        $bakManifest = @{
            fm27_version = $manifest.fm27_version
            created_utc = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
            pack_sha256 = $expectedSha
            pack_size = $expectedSize
            schema_sha256 = $schemaHashes
        } | ConvertTo-Json -Depth 4
        $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
        [System.IO.File]::WriteAllText($manTmp, ($bakManifest + "`n"), $utf8NoBom)
        $bakOps.Add([pscustomobject]@{ Dst = $backupManPath; Tmp = $manTmp; Rec = "$backupManPath.fm27bak.$bakNonce"; HadOrig = $false })
        foreach ($op in $bakOps) {
            Move-Item -LiteralPath $op.Tmp -Destination $op.Dst -Force
            $bakCommitted.Add($op)
        }
    } catch {
        Invoke-RollbackOps $bakCommitted $bakOps
        throw "Backup creation failed and rolled back cleanly: $($_.Exception.Message)"
    }
}

$nonce = [Guid]::NewGuid().ToString("N")
$ops = New-Object System.Collections.Generic.List[object]
$committed = New-Object System.Collections.Generic.List[object]
try {
    $packTmp = "$packPath.fm27tmp.$nonce"
    $packRec = "$packPath.fm27bak.$nonce"
    $packHadOrig = Test-Path -LiteralPath $packPath
    $ops.Add([pscustomobject]@{ Dst = $packPath; Tmp = $packTmp; Rec = $packRec; HadOrig = $packHadOrig })
    [System.IO.File]::WriteAllBytes($packTmp, $baseBytes)
    if ($packHadOrig) { Copy-Item -LiteralPath $packPath -Destination $packRec -Force }
    foreach ($sn in $schemaNames) {
        $srcFile = if ($modSchemas -contains $sn) { Join-Path (Join-Path $PSScriptRoot "schemas") $sn } else { Join-Path $backupDir $sn }
        $dstSchema = Join-Path $schemasDir $sn
        $sTmp = "$dstSchema.fm27tmp.$nonce"
        $sRec = "$dstSchema.fm27bak.$nonce"
        $hadOrig = Test-Path -LiteralPath $dstSchema
        $ops.Add([pscustomobject]@{ Dst = $dstSchema; Tmp = $sTmp; Rec = $sRec; HadOrig = $hadOrig })
        Copy-Item -LiteralPath $srcFile -Destination $sTmp -Force
        if ($hadOrig) { Copy-Item -LiteralPath $dstSchema -Destination $sRec -Force }
    }
    foreach ($op in $ops) {
        Move-Item -LiteralPath $op.Tmp -Destination $op.Dst -Force
        $committed.Add($op)
    }
} catch {
    Invoke-RollbackOps $committed $ops
    throw "Apply failed and rolled back cleanly (close FM27 if running): $($_.Exception.Message)"
}
foreach ($op in $committed) {
    if (Test-Path -LiteralPath $op.Rec) { Remove-Item -LiteralPath $op.Rec -Force -ErrorAction SilentlyContinue }
}
Write-Output "APPLY PASS: patched $($bytePatches.Count) byte(s) and $($modSchemas.Count) schema(s)."
"#;

const REVERT_HEADER: &str = r#"param(
    [string]$Fm27Dir = "C:\Program Files (x86)\Steam\steamapps\common\Football Manager 27"
)
"#;

const REVERT_BODY: &str = r#"
$manifestPath = Join-Path $PSScriptRoot "pack_patch_manifest.json"
if (-not (Test-Path -LiteralPath $manifestPath)) { throw "Missing pack_patch_manifest.json next to script." }
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$root = [System.IO.Path]::GetFullPath($Fm27Dir)
$sianimDir = Join-Path $root "shared\data\sianim"
$packPath = Join-Path $sianimDir "animations\pack.cat"
$schemasDir = Join-Path $sianimDir "schemas"
$backupDir = Join-Path $root ($manifest.backup_subdir -replace "/", "\")
$backupPack = Join-Path $backupDir "pack.cat"
$expectedSha = [string]$manifest.expected_pack_sha256
$expectedSize = [int64]$manifest.expected_pack_size
$schemaNames = @("kick_skill_basic.json", "kick_skill_flair.json", "kick_skill_rare.json")
$knownClips = @($manifest.known_clip_patches)

if (-not (Test-Path -LiteralPath $packPath)) { throw "pack.cat not found: $packPath" }
$liveInfo = Get-Item -LiteralPath $packPath
if ($liveInfo.Length -ne $expectedSize) {
    throw "Unsupported live pack.cat size ($($liveInfo.Length) != $expectedSize). Refusing to overwrite with FM27 $($manifest.fm27_version) backup."
}
$liveSha = (Get-FileHash -LiteralPath $packPath -Algorithm SHA256).Hash.ToLowerInvariant()
$liveBytes = [System.IO.File]::ReadAllBytes($packPath)
if (($liveSha -ne $expectedSha) -and (-not (Test-PackKnownPatched $liveBytes $expectedSha $knownClips))) {
    throw "Unsupported live pack.cat SHA-256 ($liveSha). Refusing to overwrite with FM27 $($manifest.fm27_version) backup."
}

Assert-ValidBackup $backupDir $schemaNames $expectedSha $expectedSize $manifest.vanilla_schemas

$nonce = [Guid]::NewGuid().ToString("N")
$ops = New-Object System.Collections.Generic.List[object]
$committed = New-Object System.Collections.Generic.List[object]
try {
    $packHadOrig = Test-Path -LiteralPath $packPath
    $ops.Add([pscustomobject]@{ Src = $backupPack; Dst = $packPath; Tmp = "$packPath.fm27tmp.$nonce"; Rec = "$packPath.fm27bak.$nonce"; HadOrig = $packHadOrig })
    foreach ($sn in $schemaNames) {
        $dstSchema = Join-Path $schemasDir $sn
        $hadOrig = Test-Path -LiteralPath $dstSchema
        $ops.Add([pscustomobject]@{ Src = (Join-Path $backupDir $sn); Dst = $dstSchema; Tmp = "$dstSchema.fm27tmp.$nonce"; Rec = "$dstSchema.fm27bak.$nonce"; HadOrig = $hadOrig })
    }
    foreach ($op in $ops) {
        Copy-Item -LiteralPath $op.Src -Destination $op.Tmp -Force
        if ($op.HadOrig) { Copy-Item -LiteralPath $op.Dst -Destination $op.Rec -Force }
    }
    foreach ($op in $ops) {
        Move-Item -LiteralPath $op.Tmp -Destination $op.Dst -Force
        $committed.Add($op)
    }
} catch {
    Invoke-RollbackOps $committed $ops
    throw "Revert failed and rolled back cleanly (close FM27 if running): $($_.Exception.Message)"
}
foreach ($op in $committed) {
    if (Test-Path -LiteralPath $op.Rec) { Remove-Item -LiteralPath $op.Rec -Force -ErrorAction SilentlyContinue }
}

$restoredSha = (Get-FileHash -LiteralPath $packPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($restoredSha -ne $expectedSha) { throw "Post-revert pack.cat SHA-256 verification failed ($restoredSha)." }
Write-Output "REVERT PASS: restored vanilla pack.cat and schemas (SHA-256 verified: $restoredSha)."
"#;

pub(crate) fn render_apply_ps1() -> String {
    format!("{APPLY_HEADER}{PS1_COMMON_HELPERS}{APPLY_BODY}")
}

pub(crate) fn render_revert_ps1() -> String {
    format!("{REVERT_HEADER}{PS1_COMMON_HELPERS}{REVERT_BODY}")
}
