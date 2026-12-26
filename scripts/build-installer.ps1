# Build sanitized release binary, Inno Setup installer, portable ZIP, SHA256SUMS, and release notes.
param(
    [switch]$Offline,
    [switch]$SkipRustBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoToml = Get-Content -Raw -Path (Join-Path $repoRoot 'Cargo.toml')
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
Compress-Archive -Path (Join-Path $stageDir '*') -DestinationPath $portableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stageDir

# Generate SHA256SUMS.txt
$artifacts = @($setupExe, $portableZip)
$sumLines = foreach ($a in $artifacts) {
    $hash = (Get-FileHash -Path $a -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $a)"
}
$sumPath = Join-Path $distDir 'SHA256SUMS.txt'
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($sumPath, (($sumLines -join "`n") + "`n"), $utf8NoBom)

# Generate draft GitHub Release notes in dist/
$releaseNotes = @"
# ClearTerm v$version

> **AI-Generated Project Notice**: ClearTerm's source code, documentation, and installer scripts are generated and improved by AI.

PuTTY 수준의 초고속 반응성, 강제 음성 푸시 없는 스크린 리더 접근성(NVDA, JAWS, 내레이터, 센스리더), 그리고 정확한 VT100/VT220/xterm 에뮬레이션을 제공하는 Windows 네이티브(Rust + Win32 GDI + ConPTY + Bounded UIA) 멀티 탭 터미널 에뮬레이터의 첫 번째 릴리스입니다.

## 다운로드 (Downloads)

- **설치 프로그램 (권장 / Installer)**: ``ClearTerm-$version-x64-setup.exe``
  - 한국어/영어 자동 지원 (Inno Setup 6), 관리자 권한 없이 사용자 영역 설치 가능(전체 사용자 설치 선택 지원), 선택적 `PATH` 등록 및 깔끔한 제거 지원.
- **포터블 (Portable ZIP)**: ``ClearTerm-$version-x64-portable.zip``
  - 압축 해제 후 ``clearterm.exe`` 바로 실행.
- **무결성 검증 (Checksums)**: ``SHA256SUMS.txt``

## 주요 특징 (Highlights)

- **멈춤 없는 대량 출력 및 반응성**: 전용 PTY 읽기/종료 감시 스레드, ``PeekNamedPipe`` 동적 배칭(``<1ms`` 대화형 반응, 60fps 폭주 제한), ``O(viewport)`` Bounded UIA 및 ``BurstController``.
- **스크린 리더 친화적 접근성**: 강제 음성 푸시 미사용, 스크린 리더 자체 동적 변경 읽기(``NVDA+5``) 존중, 키보드·마우스·``NVDA+L`` 탐색 및 포커스 상실/복귀 재바인딩, Enter 직후 셸 프롬프트 중복 낭독 방지, 불필요한 UIA 이름 변경 이벤트 차단.
- **정확한 VT/xterm 에뮬레이션 & Windows SSH·Vim·tmux 호환**: 16/256/TrueColor, 대체 화면(``?1049``), ``DECSTBM``, 한글 전각/IME 추적, ``Ctrl+Space``(``0x00``) 등 PuTTY/xterm 호환 키 인코딩, ``OSC 0/1/2/30`` 및 ``CSI 22/23t`` 제목 스택.
- **네이티브 Win32 UX & 보안**: 멀티 탭, 셸 종료 정책(``Always``/``OnlyOnCleanExit``/``Never``), 화면 크기 제한(기본 ``24L x 80C``) 및 중앙 배치, 한국어/영어 자동 로케일, ``VS_VERSION_INFO``·아이콘·매니페스트 내장, Bracketed Paste 탈출 시퀀스 방어, 외부 통신/텔레메트리 0건.
- **라이선스**: GNU GPLv3 (``GPL-3.0-or-later``).
"@
$notesPath = Join-Path $distDir "RELEASE_NOTES_v$version.md"
[System.IO.File]::WriteAllText($notesPath, ($releaseNotes.Replace("`r`n", "`n") + "`n"), $utf8NoBom)

Write-Output "=== Release Artifacts Ready ==="
Get-ChildItem $distDir | Select-Object Name, Length | Format-Table -AutoSize
Get-Content $sumPath
