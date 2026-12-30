# Builds Alo and its speech server into dist\. With -Zip it also packs the release archive.
param([switch]$Zip)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$dist = Join-Path $root 'dist'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$flags = $env:RUSTFLAGS
$env:RUSTFLAGS = "$flags --remap-path-prefix=$root=alo-dictation".Trim()   # no local paths inside the programs
try {
    foreach ($part in 'server', 'app') {
        cargo build --release --manifest-path "$root\$part\Cargo.toml" --target-dir $target
        if ($LASTEXITCODE) { throw "$part did not build" }
    }
} finally { $env:RUSTFLAGS = $flags }
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item "$target\release\alo.exe", "$target\release\tinyasr-server.exe", "$root\THIRD-PARTY.md" $dist -Force
Copy-Item "$root\LICENSE" "$dist\LICENSE.txt" -Force
Copy-Item "$root\vendor\tinyasr\LICENSE" "$dist\TINYASR-LICENSE.txt" -Force
if ($Zip) {
    $files = 'alo.exe', 'tinyasr-server.exe', 'LICENSE.txt', 'TINYASR-LICENSE.txt', 'THIRD-PARTY.md' | ForEach-Object { "$dist\$_" }
    Compress-Archive -Path $files -DestinationPath "$dist\alo-dictation-windows-x64.zip" -Force
}
"Done: $dist"
