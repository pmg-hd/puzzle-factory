#!/bin/sh
# Cross-compiles the Windows build from Linux (needs mingw-w64). On Windows: cargo build --release -p pf-game
set -eu
cd "$(dirname "$0")/.."
rustup target add x86_64-pc-windows-gnu >/dev/null
CARGO_TARGET_DIR="$PWD/target-win" cargo build --release --locked -p pf-game --target x86_64-pc-windows-gnu
# Libraries of the compiler are not on the PCs of the players.
if x86_64-w64-mingw32-objdump -p target-win/x86_64-pc-windows-gnu/release/puzzle-factory.exe | grep -Ei 'DLL Name: (lib|SDL)'; then
    echo "build_windows: these have to be linked statically" >&2; exit 1
fi
mkdir -p dist
cp target-win/x86_64-pc-windows-gnu/release/puzzle-factory.exe dist/
echo "dist/puzzle-factory.exe"
