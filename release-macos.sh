#!/bin/sh
# Builds the macOS installers of a tag, adds them to its draft release and
# publishes that. Needs: cargo install cargo-packager --version 0.11.8
set -eu
tag=${1:?usage: ./release-macos.sh v0.1.0}
[ -z "$(git status --porcelain)" ] || { echo "uncommitted changes" >&2; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse "$tag^{commit}")" ] || { echo "$tag is not checked out" >&2; exit 1; }

rm -rf dist/release
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add "$target"
  cargo build --locked --release --target "$target"
  # Apple silicon programs are signed when they are linked, Intel ones are not,
  # and the packager cannot sign the app while the second program has none.
  codesign --force -s - "target/$target/release/clhop" "target/$target/release/clhop-app"
  cargo packager --release --target "$target" --formats dmg --out-dir "$PWD/dist/release"
done

gh release download "$tag" --dir dist/release --pattern '*.exe' --pattern '*.deb' --pattern '*.AppImage'
cd dist/release
shasum -a 256 *.dmg *.exe *.deb *.AppImage > SHA256SUMS
gh release upload "$tag" *.dmg SHA256SUMS --clobber
gh release edit "$tag" --draft=false --latest
