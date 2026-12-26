# Build a clean release binary with local machine/user paths remapped out of the PE binary.
param(
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }

$remapFlags = @(
    "--remap-path-prefix=$cargoHome=/cargo"
    "--remap-path-prefix=$rustupHome=/rustup"
    "--remap-path-prefix=$env:USERPROFILE=/user"
    "--remap-path-prefix=$repoRoot=/src"
) -join ' '

$prevRustFlags = $env:RUSTFLAGS
try {
    if ($prevRustFlags) {
        $env:RUSTFLAGS = "$prevRustFlags $remapFlags"
    } else {
        $env:RUSTFLAGS = $remapFlags
    }
    $argsList = @('build', '--release', '--manifest-path', (Join-Path $repoRoot 'Cargo.toml'))
    if ($Offline) {
        $argsList += '--offline'
    }
    & cargo @argsList
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    $env:RUSTFLAGS = $prevRustFlags
}
