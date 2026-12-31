#!/bin/bash
# Builds Sealo.app for Apple and Intel chips, and dist/Sealo.dmg. Needs Rust and Xcode's command line tools.
set -euo pipefail
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=14.0
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=sealo --remap-path-prefix=$HOME=home"
out=target/mac; app=$out/Sealo.app
rm -rf $out; mkdir -p $app/Contents/{MacOS,Resources} dist

for arch in arm64:aarch64 x86_64:x86_64; do
  swift=${arch%%:*}; rust=${arch##*:}-apple-darwin
  rustup target add $rust
  cargo build --release --manifest-path server/Cargo.toml --target $rust --target-dir target
  cargo build --release --lib --manifest-path app/Cargo.toml --target $rust --target-dir target
  swiftc -O -swift-version 5 -target $swift-apple-macos14.0 -import-objc-header mac/sealo.h mac/Sealo.swift \
    target/$rust/release/libsealo_core.a -framework CoreText -framework CoreGraphics -o $out/Sealo-$swift
  strip -x $out/Sealo-$swift
done
lipo -create -output $app/Contents/MacOS/Sealo $out/Sealo-arm64 $out/Sealo-x86_64
lipo -create -output $app/Contents/MacOS/tinyasr-server target/{aarch64,x86_64}-apple-darwin/release/tinyasr-server

set=$out/icon.iconset; mkdir $set
for n in 16 32 128 256 512; do
  sips -z $n $n mac/icon.png --out $set/icon_${n}x$n.png >/dev/null
  sips -z $((n * 2)) $((n * 2)) mac/icon.png --out $set/icon_${n}x$n@2x.png >/dev/null
done
iconutil -c icns -o $app/Contents/Resources/Sealo.icns $set
cp LICENSE $app/Contents/Resources/LICENSE.txt
cp vendor/tinyasr/LICENSE $app/Contents/Resources/TINYASR-LICENSE.txt
cp THIRD-PARTY.md $app/Contents/Resources/
sed "s/VERSION/$version/g" mac/Info.plist > $app/Contents/Info.plist
plutil -lint $app/Contents/Info.plist

# signed without a certificate: enough to run, not enough for macOS to know the maker
codesign --force -s - $app/Contents/MacOS/tinyasr-server
codesign --force -s - $app
codesign --verify --strict --deep $app

disk=$out/disk; mkdir $disk; cp -R $app $disk/; ln -s /Applications $disk/Applications
hdiutil create -quiet -volname Sealo -srcfolder $disk -format UDZO -ov dist/Sealo.dmg
ls -la dist/Sealo.dmg $app/Contents/MacOS
