#!/bin/sh
set -eu
# Arguments: owner/repository, vX.Y.Z, path to the publisher's private Minisign key.
repo=${1:?Provide owner/repository}
tag=${2:?Provide tag}
key=${3:?Provide signing key file}
mkdir -p dist/updates
for platform in macos-universal linux-x64 windows-x64.exe; do
    case "$platform" in
        macos-universal) src='dist/Ilmek.app/Contents/MacOS/ilmek' ;;
        linux-x64) src=target/x86_64-unknown-linux-gnu/release/ilmek ;;
        windows-x64.exe) src=dist/Ilmek-Windows-x64.exe ;;
    esac
    asset="Ilmek-$platform"
    cp "$src" "dist/updates/$asset"
    minisign -S -s "$key" -m "dist/updates/$asset" -t "$repo $tag $asset"
done
