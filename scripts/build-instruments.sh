#!/bin/bash
# Build the two universal macOS instruments without touching any installed plug-ins.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
if [ "$(uname -s)" != Darwin ]; then echo 'Use macOS to build NOTE Instruments.' >&2; exit 1; fi
tests=OFF
case "${1:-}" in
    --with-tests) tests=ON ;;
    '') ;;
    *) echo 'Usage: scripts/build-instruments.sh [--with-tests]' >&2; exit 2 ;;
esac
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=11.0
build="${NOTE_INSTRUMENT_BUILD:-$root/artifacts/instrument-build}"
mkdir -p "$build"
build="$(cd "$build" && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$build/target}"
export CMAKE_BUILD_PARALLEL_LEVEL="${CMAKE_BUILD_PARALLEL_LEVEL:-4}"
# Keep local account and checkout paths out of Rust panic strings. Cargo's
# unit separator preserves spaces in a path. Leave custom compiler flags intact.
if [[ -z "${RUSTFLAGS:-}" && -z "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then
    export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"$'\x1f'"--remap-path-prefix=$root=/note"$'\x1f'"--remap-path-prefix=$build=/build"
fi
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --locked --release --manifest-path rust/note-plugin/Cargo.toml --target "$target"
done
lipo -create "$CARGO_TARGET_DIR"/{aarch64,x86_64}-apple-darwin/release/libnote_plugin.a -output "$build/libnote_plugin.a"

# The default source is hash-verified in CMake. An existing JUCE checkout
# makes repeated local builds possible offline.
args=("-DNOTE_TEST_HOST=$tests")
if [[ -n "${NOTE_JUCE_SOURCE:-}" ]]; then args+=("-DFETCHCONTENT_SOURCE_DIR_JUCE=$NOTE_JUCE_SOURCE"); fi
cmake -S plugins/instrument -B "$build/cmake" -DCMAKE_BUILD_TYPE=Release \
    '-DCMAKE_OSX_ARCHITECTURES=arm64;x86_64' -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 \
    "-DNOTE_RUST_LIBRARY=$build/libnote_plugin.a" "${args[@]}"
cmake --build "$build/cmake" --config Release --target NoteInstruments_VST3 NoteInstruments_AU
for file in 'VST3/NOTE Instruments.vst3' 'AU/NOTE Instruments.component'; do
    bundle="$build/cmake/NoteInstruments_artefacts/Release/$file"
    executable="$bundle/Contents/MacOS/NOTE Instruments"
    lipo "$executable" -verify_arch arm64 x86_64
    # Include redistribution terms before signing so both formats carry them.
    mkdir -p "$bundle/Contents/Resources"
    cp LICENSE "$bundle/Contents/Resources/LICENSE.txt"
    cp THIRD_PARTY_NOTICES.md "$bundle/Contents/Resources/"
    codesign --force --sign - --timestamp=none "$bundle"
    codesign --verify --strict --all-architectures "$bundle"
    echo "$bundle"
done
if [[ $tests == ON ]]; then
    # Made-up instruments for the host checks below.
    export NOTE_TEST_FIXTURES="$build/fixtures"
    export NOTE_LIBRARY_DIR="$build/fixtures/no-library"
    cargo test --locked --manifest-path rust/note-plugin/Cargo.toml
    cmake --build "$build/cmake" --config Release --target NoteHostProbe NoteSnapshot
    "$build/cmake/NoteSnapshot" "$build/editor.png" default 26
    # The built Audio Unit is registered inside the probe, not installed.
    for file in 'VST3/NOTE Instruments.vst3' 'AU/NOTE Instruments.component'; do
        "$build/cmake/NoteHostProbe_artefacts/Release/NoteHostProbe" \
            "$build/cmake/NoteInstruments_artefacts/Release/$file" "$NOTE_TEST_FIXTURES/tape-bell.noteinstrument"
    done
fi
