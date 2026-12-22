#!/bin/sh
# Check this Mac has what building NOTE from source needs:
#
#   sh scripts/setup.sh
#
# It installs nothing. For each missing piece it prints the one command that installs it.
# (People who only want to use NOTE need none of this: see the one line on prvctice.com/note.)
set -u

NODE_MAJOR=22      # Node 22 or later (docs/testing.md)
RUST_MIN=1.95      # rust/native-window/Cargo.toml rust-version
cd "$(dirname "$0")/.." || exit 1
missing=0
ok() { printf '  ok       %s\n' "$1"; }
need() { printf '  MISSING  %s\n           %s\n' "$1" "$2"; missing=$((missing + 1)); }
at_least() { # at_least <have> <need>: dotted versions
    awk -v have="$1" -v need="$2" 'BEGIN {
        split(have, h, "."); split(need, n, ".")
        for (i = 1; i <= 3; i++) { if (h[i] + 0 > n[i] + 0) exit 0; if (h[i] + 0 < n[i] + 0) exit 1 }
    }'
}
PATH=$PATH:$HOME/.cargo/bin

printf 'Building NOTE needs:\n'
release="npm run release:mac"
if [ "${1:-}" = --universal ]; then
    release="npm run release:mac -- --universal"
    case "$(uname -s)-$(uname -m)" in
        Darwin-arm64|Darwin-x86_64) ok "a Mac for the universal build" ;;
        *) need "a 64-bit Mac" "Build the universal app on macOS." ;;
    esac
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        if rustup target list --installed 2>/dev/null | grep -qx "$target"; then
            ok "Rust target $target"
        else
            need "Rust target $target" "rustup target add $target"
        fi
    done
elif [ "$(uname -s)" = Darwin ] && { [ "$(uname -m)" = arm64 ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; }; then
    ok "a Mac with Apple silicon for the standard release"
else
    need "a Mac with Apple silicon" "For a universal Mac build, run sh scripts/setup.sh --universal."
fi

if xcode-select -p >/dev/null 2>&1 && xcrun --find clang >/dev/null 2>&1; then
    ok "Xcode command line tools ($(xcode-select -p))"
else
    need "Xcode command line tools (clang, codesign, otool)" "xcode-select --install"
fi

if command -v rustc >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1; then
    rust=$(rustc --version | awk '{ print $2 }')
    if at_least "$rust" "$RUST_MIN"; then ok "Rust $rust"; else need "Rust $RUST_MIN or later (you have $rust)" "rustup update stable"; fi
    if ! command -v rustup >/dev/null 2>&1; then
        need "rustup, to add Rust's WebAssembly target" "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    elif rustup target list --installed | grep -qx wasm32-unknown-unknown; then
        ok "Rust's WebAssembly target (wasm32-unknown-unknown)"
    else
        need "Rust's WebAssembly target" "rustup target add wasm32-unknown-unknown"
    fi
else
    need "Rust $RUST_MIN or later, with its WebAssembly target" \
        "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   (then: rustup target add wasm32-unknown-unknown)"
fi

if command -v cmake >/dev/null 2>&1 && at_least "$(cmake --version | awk 'NR==1 {print $3}')" "3.14"; then
    ok "CMake for Ableton Link"
else
    need "CMake 3.14 or newer for Ableton Link" "brew install cmake"
fi
if command -v node >/dev/null 2>&1; then
    node=$(node --version | sed 's/^v//')
    if at_least "$node" "$NODE_MAJOR"; then ok "Node $node"; else need "Node $NODE_MAJOR or later (you have $node)" "brew install node   (or the installer from https://nodejs.org)"; fi
else
    need "Node $NODE_MAJOR or later" "brew install node   (or the installer from https://nodejs.org)"
fi

printf '\nIn this checkout:\n'
if [ -f node_modules/typescript/package.json ]; then ok "TypeScript (node_modules)"; else need "TypeScript, NOTE's one npm package" "npm ci"; fi
optional() { printf '  optional %s\n           %s\n' "$1" "$2"; }
if node scripts/fetch-signal-media.mjs --check >/dev/null 2>&1; then
    ok "the scenes' footage (scenes/signal/assets, scenes/blue-hour/assets)"
else
    optional "the scenes' footage (about 820 MB from prvctice.com, not kept in Git; without it Signal and Shimmer show stills and Blue Hour does not open)" \
        "npm run fetch:media   (or build with: npm run release:mac -- --without-media)"
fi
printf '\n'
if [ "$missing" = 0 ]; then
    printf 'Everything needed is here. Build and run the web version with: npm run dev\nMake the Mac app with: %s\n' "$release"
else
    printf '%s missing. Run the command under each, then run this again.\n' "$missing"
    exit 1
fi
