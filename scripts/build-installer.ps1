# Build sanitized release binary, Inno Setup installer, portable ZIP, SHA256SUMS, and versioned release notes.
param(
    [switch]$Offline,
    [switch]$SkipRustBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$cargoToml = [System.IO.File]::ReadAllText((Join-Path $repoRoot 'Cargo.toml'), $utf8NoBom)
if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
} else {
    throw 'Could not parse package version from Cargo.toml'
}

Write-Output "=== Packaging ClearTerm v$version ==="

if (-not $SkipRustBuild) {
    $buildScript = Join-Path $PSScriptRoot 'build-release.ps1'
    if ($Offline) {
        & $buildScript -Offline
    } else {
        & $buildScript
    }
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}

$exePath = Join-Path $repoRoot 'target\release\clearterm.exe'
if (-not (Test-Path $exePath)) {
    throw "Release binary not found at $exePath"
}

$distDir = Join-Path $repoRoot 'dist'
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

# Locate Inno Setup compiler (ISCC.exe)
$isccCandidates = @()
$isccCmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
if ($isccCmd) { $isccCandidates += $isccCmd.Source }
$isccCandidates += @(
    'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
    'C:\Program Files\Inno Setup 6\ISCC.exe',
    'C:\Program Files (x86)\Inno Setup 5\ISCC.exe',
    'C:\Program Files\Inno Setup 5\ISCC.exe'
)
$iscc = $isccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    throw 'Inno Setup compiler (ISCC.exe) not found. Please install Inno Setup 6.'
}

Write-Output "Using ISCC: $iscc"
$issPath = Join-Path $repoRoot 'installer\clearterm.iss'
& $iscc "/DAppVersion=$version" $issPath
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$setupExe = Join-Path $distDir "ClearTerm-$version-x64-setup.exe"
if (-not (Test-Path $setupExe)) {
    throw "Expected installer not found at $setupExe"
}

# Build portable ZIP package
$portableZip = Join-Path $distDir "ClearTerm-$version-x64-portable.zip"
$stageDir = Join-Path $distDir "_portable_stage"
if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
if (Test-Path $portableZip) { Remove-Item -Force $portableZip }
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
Copy-Item $exePath $stageDir
Copy-Item (Join-Path $repoRoot 'LICENSE') $stageDir
Copy-Item (Join-Path $repoRoot 'THIRD_PARTY_LICENSES.md') $stageDir
Copy-Item (Join-Path $repoRoot 'README.md') $stageDir
if (Test-Path (Join-Path $repoRoot 'CHANGELOG.md')) {
    Copy-Item (Join-Path $repoRoot 'CHANGELOG.md') $stageDir
}
Compress-Archive -Path (Join-Path $stageDir '*') -DestinationPath $portableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stageDir

# Generate version-specific SHA256SUMS.txt
$artifacts = @($setupExe, $portableZip)
$sumLines = foreach ($a in $artifacts) {
    $hash = (Get-FileHash -Path $a -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $a)"
}
$sumPath = Join-Path $distDir 'SHA256SUMS.txt'
[System.IO.File]::WriteAllText($sumPath, (($sumLines -join "`n") + "`n"), $utf8NoBom)

# Prepare version-specific release notes from docs/releases/v<version>.md (fallback: CHANGELOG.md)
# Read explicitly as UTF-8 so Windows PowerShell 5.1 never mis-decodes UTF-8 Korean text as CP949.
$versionNoteSrc = Join-Path $repoRoot "docs\releases\v$version.md"
$notesPath = Join-Path $distDir "RELEASE_NOTES_v$version.md"
if (Test-Path $versionNoteSrc) {
    $noteBody = [System.IO.File]::ReadAllText($versionNoteSrc, $utf8NoBom)
    [System.IO.File]::WriteAllText($notesPath, ($noteBody.Replace("`r`n", "`n")), $utf8NoBom)
} else {
    $fallback = "# ClearTerm v$version`n`nSee CHANGELOG.md for full details.`n"
    [System.IO.File]::WriteAllText($notesPath, $fallback, $utf8NoBom)
}

Write-Output "=== Release Artifacts Ready (v$version) ==="
Get-ChildItem $distDir | Where-Object { $_.Name -like "*$version*" -or $_.Name -eq 'SHA256SUMS.txt' } | Select-Object Name, Length | Format-Table -AutoSize
Get-Content $sumPath
