function Test-HasDotnetSdk {
    if ($null -eq (Get-Command "dotnet" -ErrorAction SilentlyContinue)) {
        return $false
    }
    $sdks = @(& dotnet --list-sdks 2>$null)
    if ($LASTEXITCODE -ne 0) {
        return $false
    }
    foreach ($line in $sdks) {
        if (-not [string]::IsNullOrWhiteSpace([string]$line)) {
            return $true
        }
    }
    return $false
}

function Find-RoslynCsc {
    $vswhere = "C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
        $found = @(& $vswhere -all -products * -find "MSBuild\**\Roslyn\csc.exe" 2>$null)
        foreach ($cand in $found) {
            $trimmed = ([string]$cand).Trim()
            if (-not [string]::IsNullOrWhiteSpace($trimmed) -and (Test-Path -LiteralPath $trimmed -PathType Leaf)) {
                return $trimmed
            }
        }
    }
    $patterns = @(
        "C:\Program Files\Microsoft Visual Studio\*\*\MSBuild\*\Bin\Roslyn\csc.exe",
        "C:\Program Files (x86)\Microsoft Visual Studio\*\*\MSBuild\*\Bin\Roslyn\csc.exe"
    )
    foreach ($pat in $patterns) {
        $matches = @(Get-Item -Path $pat -ErrorAction SilentlyContinue | Sort-Object -Property FullName -Descending)
        if ($matches.Count -gt 0) {
            return $matches[0].FullName
        }
    }
    return $null
}

function Get-Fm27CscReferencePaths {
    param([Parameter(Mandatory = $true)][string]$GameDir)
    $relRefs = @(
        @("dotnet", "System.Private.CoreLib.dll"),
        @("dotnet", "System.Runtime.dll"),
        @("dotnet", "System.Runtime.InteropServices.dll"),
        @("dotnet", "netstandard.dll"),
        @("BepInEx", "core", "BepInEx.Core.dll"),
        @("BepInEx", "core", "BepInEx.Unity.IL2CPP.dll"),
        @("BepInEx", "core", "BepInEx.Unity.Common.dll")
    )
    $resolved = New-Object System.Collections.Generic.List[string]
    foreach ($parts in $relRefs) {
        $full = $GameDir
        foreach ($p in $parts) { $full = Join-Path $full $p }
        $resolved.Add($full)
    }
    return $resolved.ToArray()
}

function Get-Fm27PanelCscReferencePaths {
    param([Parameter(Mandatory = $true)][string]$GameDir)
    $relRefs = @(
        @("dotnet", "System.Private.CoreLib.dll"),
        @("dotnet", "System.Runtime.dll"),
        @("dotnet", "System.Runtime.InteropServices.dll"),
        @("dotnet", "System.Collections.dll"),
        @("dotnet", "System.Collections.Concurrent.dll"),
        @("dotnet", "System.Text.Json.dll"),
        @("dotnet", "System.Memory.dll"),
        @("dotnet", "System.Linq.dll"),
        @("dotnet", "System.Diagnostics.Process.dll"),
        @("dotnet", "System.ComponentModel.Primitives.dll"),
        @("dotnet", "System.Threading.dll"),
        @("dotnet", "System.Threading.Tasks.dll"),
        @("dotnet", "netstandard.dll"),
        @("BepInEx", "core", "BepInEx.Core.dll"),
        @("BepInEx", "core", "BepInEx.Unity.Common.dll"),
        @("BepInEx", "core", "BepInEx.Unity.IL2CPP.dll"),
        @("BepInEx", "core", "Il2CppInterop.Common.dll"),
        @("BepInEx", "core", "Il2CppInterop.Runtime.dll"),
        @("BepInEx", "interop", "Il2Cppmscorlib.dll"),
        @("BepInEx", "interop", "UnityEngine.CoreModule.dll"),
        @("BepInEx", "interop", "UnityEngine.ImageConversionModule.dll"),
        @("BepInEx", "interop", "UnityEngine.TextCoreTextEngineModule.dll"),
        @("BepInEx", "interop", "UnityEngine.TextRenderingModule.dll"),
        @("BepInEx", "interop", "UnityEngine.UIElementsModule.dll"),
        @("BepInEx", "interop", "Unity.InputSystem.dll"),
        @("BepInEx", "interop", "SI.Core.dll"),
        @("BepInEx", "interop", "SI.Bindable.dll"),
        @("BepInEx", "interop", "SI.Bindable.Reference.Core.dll"),
        @("BepInEx", "interop", "SI.Input.dll"),
        @("BepInEx", "interop", "SI.UI.dll"),
        @("BepInEx", "interop", "FM.Input.dll"),
        @("BepInEx", "interop", "FM.UI.dll"),
        @("BepInEx", "interop", "FM.Match.dll")
    )
    $resolved = New-Object System.Collections.Generic.List[string]
    foreach ($parts in $relRefs) {
        $full = $GameDir
        foreach ($p in $parts) { $full = Join-Path $full $p }
        $resolved.Add($full)
    }
    return $resolved.ToArray()
}

function Invoke-RoslynLibraryBuild {
    param(
        [Parameter(Mandatory = $true)][string]$CscExe,
        [Parameter(Mandatory = $true)][string]$RepoRoot,
        [Parameter(Mandatory = $true)][string]$GameDir,
        [Parameter(Mandatory = $true)][string]$SourceDir,
        [Parameter(Mandatory = $true)][string]$OutDll,
        [Parameter(Mandatory = $true)][string[]]$RefPaths
    )
    $csFiles = @(Get-ChildItem -LiteralPath $SourceDir -Filter "*.cs" -File | ForEach-Object { $_.FullName })
    if ($csFiles.Count -eq 0) {
        throw "No C# source files found in $SourceDir"
    }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $OutDll) | Out-Null
    $argsList = New-Object System.Collections.Generic.List[string]
    foreach ($flag in @(
        "/nologo",
        "/target:library",
        "/nostdlib+",
        "/noconfig",
        "/langversion:latest",
        "/optimize+",
        "/deterministic+",
        "/debug-",
        "/unsafe+",
        "/warnaserror+",
        "/pathmap:$RepoRoot=.,$GameDir=FM27",
        "/out:$OutDll"
    )) {
        $argsList.Add($flag)
    }
    foreach ($r in $RefPaths) { $argsList.Add("/reference:$r") }
    foreach ($f in $csFiles) { $argsList.Add($f) }
    Invoke-Checked -Exe $CscExe -Arguments $argsList.ToArray()
}

function Build-OptionalHeroPanelDll {
    param(
        [Parameter(Mandatory = $true)][string]$RepoRoot,
        [string]$GameDir,
        [Parameter(Mandatory = $true)][bool]$HasDotnetSdk,
        [string]$CscExe,
        [Parameter(Mandatory = $true)][string]$OutDll
    )
    $panelDir = [System.IO.Path]::Combine($RepoRoot, "plugin-panel")
    $panelProj = [System.IO.Path]::Combine($panelDir, "FM27EngineTuner.Panel.csproj")
    if (-not (Test-Path -LiteralPath $panelDir -PathType Container) -or [string]::IsNullOrWhiteSpace($GameDir)) {
        Write-Host "`n[1b/6] Skipping FM27EngineTuner.Panel.dll (FM27 directory not found for interop references)." -ForegroundColor Yellow
        return $false
    }
    $panelRefs = Get-Fm27PanelCscReferencePaths -GameDir $GameDir
    foreach ($refDll in $panelRefs) {
        if (-not (Test-Path -LiteralPath $refDll -PathType Leaf)) {
            Write-Host "`n[1b/6] Skipping FM27EngineTuner.Panel.dll (missing interop assembly: $refDll)." -ForegroundColor Yellow
            return $false
        }
    }
    if ($HasDotnetSdk) {
        Write-Host "`n[1b/6] Building daily-screen Hero Panel via .NET SDK (FM27EngineTuner.Panel.dll)..." -ForegroundColor Green
        Invoke-Checked -Exe "dotnet" -Arguments @("build", $panelProj, "-c", "Release", "-p:FM27Dir=$GameDir", "-p:PathMap=$RepoRoot=.%2C$GameDir=FM27")
    } else {
        if ([string]::IsNullOrWhiteSpace($CscExe)) { $CscExe = Find-RoslynCsc }
        Write-Host "`n[1b/6] Building daily-screen Hero Panel via VS Roslyn csc.exe (FM27EngineTuner.Panel.dll)..." -ForegroundColor Green
        Invoke-RoslynLibraryBuild -CscExe $CscExe -RepoRoot $RepoRoot -GameDir $GameDir -SourceDir $panelDir -OutDll $OutDll -RefPaths $panelRefs
    }
    Assert-PeBinary -Path $OutDll -Label "FM27EngineTuner.Panel.dll"
    return $true
}
