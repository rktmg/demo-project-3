#!/usr/bin/env bash
# Builds the Windows version of YamAarStudio on Linux with MinGW and runs it under Wine. This is NOT a run on Windows; it finds what a
# type-check cannot: link errors, Win32 behaviour, paths, processes, dialogs.
#
#   scripts/windows_under_wine.sh build                      the application and the plug-in worker (release)
#   scripts/windows_under_wine.sh selftest                   opens the real window, clicks, types and resizes it
#   scripts/windows_under_wine.sh test -p yamaar-window ...  any `cargo test` arguments
#
# Needs x86_64-w64-mingw32-gcc, wine64, xvfb-run and the target: `rustup target add x86_64-pc-windows-gnu`. Without rustup, set
# YAMAAR_BUILD_STD=1: the standard library is then built from the source that comes with the toolchain (rust-src).
# CARGO, WINE and WINEPREFIX may name other programs and another folder.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
target=x86_64-pc-windows-gnu
cargo=${CARGO:-cargo}
out=${CARGO_TARGET_DIR:-$root/target}
wine=${WINE:-$(command -v wine64 || command -v wine || echo /usr/lib/wine/wine64)}
prefix=${WINEPREFIX:-$out/wine}
std=()
if [ -n "${YAMAAR_BUILD_STD:-}" ]; then
    export RUSTC_BOOTSTRAP=1
    std=(-Zbuild-std=std,panic_unwind,proc_macro,test)
fi
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}

windows_path() { printf 'Z:%s' "${1//\//\\}"; }

# Wine gets a small environment of its own: the one of a build (cargo's, a proxy's) has made Wine 9 crash at its start.
if [ "${1:-}" = --run ]; then
    shift
    pass=(HOME="$HOME" PATH="$PATH" LANG=C.UTF-8 LC_ALL=C.UTF-8 WINEPREFIX="$prefix" WINEDEBUG=-all)
    for name in DISPLAY XAUTHORITY YAMAAR_TEST_FIXTURE YAMAAR_PLUGIN_WORKER; do
        if [ -n "${!name:-}" ]; then pass+=("$name=${!name}"); fi
    done
    exec env -i "${pass[@]}" timeout -k 5 "${YAMAAR_WINE_TIMEOUT:-1800}" "$wine" "$@"
fi

case "${1:-}" in
build)
    "$cargo" build --release -p yamaar-app -p yamaar-plugin-worker "${std[@]}" --target $target
    ls -l "$out/$target/release/"*.exe
    ;;
selftest)
    "$cargo" build --release -p yamaar-app "${std[@]}" --target $target
    xvfb-run -a -s "-screen 0 1600x1000x24" "$0" --run "$out/$target/release/yamaar-gui.exe" \
        --selftest "$(windows_path "$out/windows-selftest.png")"
    ;;
test)
    shift
    "$cargo" build -p yamaar-plugin-worker "${std[@]}" --target $target
    "$cargo" rustc --release -p yamaar-test-plugins --lib --crate-type cdylib "${std[@]}" --target $target -- \
        --cfg yamaar_variants
    YAMAAR_TEST_FIXTURE=$(windows_path "$out/$target/release/yamaar_test_plugins.dll")
    YAMAAR_PLUGIN_WORKER=$(windows_path "$out/$target/debug/yamaar-plugin-worker.exe")
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="$root/scripts/windows_under_wine.sh --run"
    export YAMAAR_TEST_FIXTURE YAMAAR_PLUGIN_WORKER CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER
    xvfb-run -a -s "-screen 0 1600x1000x24" "$cargo" test --no-fail-fast "${std[@]}" --target $target "$@"
    ;;
*)
    sed -n '2,13p' "$0"
    exit 2
    ;;
esac
