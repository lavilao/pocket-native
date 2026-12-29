#!/bin/bash
# Run against the signed APK, not the staging folder. Requires NDK r27c.
set -euo pipefail
export LC_ALL=C
apk=${1:?usage: check-armv7.sh app.apk}
repo=$(cd "$(dirname "$0")/../.." && pwd)
version=$(awk -F '"' '/String LLVM = / { print $2 }' "$repo/android/app/java/io/github/pocketnative/Builder.java")
pack="llvm-${version:?}-android-armv7.tar.zst"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unzip -p "$apk" lib/armeabi-v7a/libpocketnative.so > "$tmp/engine.so"
unzip -p "$apk" "assets/$pack" > "$tmp/$pack"
unzip -p "$apk" "assets/$pack.sha256" > "$tmp/$pack.sha256"
cd "$tmp"
printf '%s  %s\n' "$(head -c64 "$pack.sha256")" "$pack" | sha256sum -c -
tar --zstd -xf "$pack" ./bin/llvm ./include ./lib
check_arm() {
    readelf -h "$1" > elf.txt
    grep -Eq 'Class: +ELF32$' elf.txt
    grep -Eq 'Machine: +ARM$' elf.txt
}
check_arm engine.so
check_arm bin/llvm
# Cross-link a fastmem game fragment using only the APK's headers and
# compiler-rt. The runner can execute NDK clang, not the phone's clang.
bin="${ANDROID_NDK:?}/toolchains/llvm/prebuilt/linux-x86_64/bin"
"$bin/clang" --target=armv7a-linux-androideabi29 -O2 -fPIC -fno-stack-protector -DRECOMP_FASTMEM \
    -ffreestanding -nostdlibinc -isystem include -I "$repo/recompiler/abi" -x c -c -o probe.o - <<'C'
#include "recomp.h"
_Static_assert(RECOMP_VIEW_OFFSET(0xc0000010u) == 16, "fastmem needs the 1 GiB mask");
uint64_t divide(uint64_t a, uint64_t b) { return a / b; }
C
"$bin/ld.lld" -shared --no-undefined -o title.so probe.o lib/libclang_rt.builtins-arm-android.a
check_arm title.so
