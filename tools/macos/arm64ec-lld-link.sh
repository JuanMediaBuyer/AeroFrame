#!/bin/sh
# Linker for `arm64ec-pc-windows-msvc` on macOS: LLVM's `lld-link` with the import libraries and C startup code of
# llvm-mingw (target/llvm-mingw), which hold ARM64EC code for everything Rust's standard library asks for.
#
# With Microsoft's own libraries in target/arm64ec-sdk, or where WINMAC_ARM64EC_SDK says
# (tools/macos/fetch-arm64ec-sdk.sh), it links with those instead. Both make a program that imports the same DLLs.
#
# Either way memcpy, memmove, memset and memcmp are arm64ec-mem.c's (WINMAC_ARM64EC_MEM=0: those of the C runtime,
# which is Wine's and has no vector code on ARM64).
set -e
here="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$here/../.." && pwd)"
SDK_DIR="${WINMAC_ARM64EC_SDK:-$ROOT/target/arm64ec-sdk}"
MINGW="${WINMAC_LLVM_MINGW:-$ROOT/target/llvm-mingw}"
[ -x "$MINGW/bin/arm64ec-w64-mingw32-clang" ] || {
    echo "llvm-mingw not found at $MINGW: run tools/macos/setup-arm64.sh" >&2
    exit 1
}
LLD_LINK="${WINMAC_LLD_LINK:-$MINGW/bin/lld-link}"

# Our objects, compiled anew when their source or the compiler changes. Links can run at the same time.
made="$ROOT/target/arm64ec-rt"
mkdir -p "$made"
object() {
    if [ ! -f "$made/$1.o" ] || [ "$here/$1.c" -nt "$made/$1.o" ] || [ "$MINGW/bin/clang" -nt "$made/$1.o" ]; then
        "$MINGW/bin/arm64ec-w64-mingw32-clang" -O2 -fno-builtin -Wno-gnu-statement-expression -c "$here/$1.c" -o "$made/$1.$$.o"
        mv -f "$made/$1.$$.o" "$made/$1.o"
    fi
}
[ "${WINMAC_ARM64EC_MEM:-1}" = 0 ] || { object arm64ec-mem; set -- "$@" "$made/arm64ec-mem.o"; }

if [ -f "$SDK_DIR/crt/lib/arm64ec/msvcrt.lib" ]; then
    exec "$LLD_LINK" \
        "/libpath:$SDK_DIR/crt/lib/arm64ec" \
        "/libpath:$SDK_DIR/sdk/lib/ucrt/arm64" \
        "/libpath:$SDK_DIR/sdk/lib/um/arm64" \
        "$@"
fi

# llvm-mingw's libraries under the names rustc uses (its aarch64 ones hold ARM64EC code too).
libs="$MINGW/aarch64-w64-mingw32/lib"
names="$made/lib"
# Links to where llvm-mingw was: made again where the folder has moved since.
if [ ! -f "$names/.done" ] || [ ! -e "$names/kernel32.lib" ]; then
    mkdir -p "$names"
    for lib in "$libs"/lib*.a; do
        name="${lib##*/lib}"
        ln -sf "$lib" "$names/${name%.a}.lib"
    done
    touch "$names/.done"
fi
object arm64ec-crt
# Microsoft's names for parts of its C runtime, which the libraries below stand in for.
n=$#
for arg in "$@"; do
    case "$arg" in
        /defaultlib:msvcrt|/defaultlib:libcmt|softintrin.lib|msvcrt.lib|oldnames.lib) ;;
        *) set -- "$@" "$arg" ;;
    esac
done
shift "$n"
for builtins in "$MINGW"/lib/clang/*/lib/windows/libclang_rt.builtins-aarch64.a; do :; done
exec "$LLD_LINK" "/libpath:$names" "$@" "$libs/crt2.o" "$made/arm64ec-crt.o" \
    mingw32.lib mingwex.lib ucrt.lib vcruntime140.lib kernel32.lib "$builtins" \
    /nodefaultlib:msvcrt /nodefaultlib:libcmt /nodefaultlib:oldnames
