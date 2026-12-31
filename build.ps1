# Builds Alo, its speech server and the one-file setup into dist\.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$dist = Join-Path $root 'dist'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$flags = $env:RUSTFLAGS
$env:RUSTFLAGS = "$flags --remap-path-prefix=$root=alo-dictation".Trim()   # no local paths inside the programs
function Build($part) {
    cargo build --release --manifest-path "$root\$part\Cargo.toml" --target-dir $target
    if ($LASTEXITCODE) { throw "$part did not build" }
}
New-Item -ItemType Directory -Force $dist | Out-Null
try {
    Build server
    Build app
    Copy-Item "$target\release\alo.exe", "$target\release\tinyasr-server.exe", "$root\THIRD-PARTY.md" $dist -Force
    Copy-Item "$root\LICENSE" "$dist\LICENSE.txt" -Force
    Copy-Item "$root\vendor\tinyasr\LICENSE" "$dist\TINYASR-LICENSE.txt" -Force
    Build setup   # carries the files above inside
    Copy-Item "$target\release\Alo-Setup.exe" $dist -Force
} finally { $env:RUSTFLAGS = $flags }
"Done: $dist"
