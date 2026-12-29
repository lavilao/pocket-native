#!/bin/bash
# build.sh [--out dir] [--test] [--32bit]: builds Pocket Native's Android
# app, pocket-native.apk in the output directory (build/ by default), inside
# a container (podman or docker). --test makes io.github.pocketnative.test,
# signed with a test key, which installs beside the real app. --32bit builds
# armeabi-v7a, for a 32-bit device, whose games have to be built for too,
# with RECOMP_FASTMEM as on any other host, the view on a 32-bit one being
# the guest's low 1 GiB; it carries no Vulkan driver, those being 64-bit.
# The real app is
# signed with the keystore in KEYSTORE (its password in KEYSTORE_PASS), kept
# by whoever releases it. LLVM_PACK names the compiler the app builds games
# with, llvm-<version>-android.tar.zst from kit/build-llvm.sh, packed in it.
# TURNIP_PACK names the Vulkan driver it carries, pocket-native-turnip-
# <version>.zip as adrenotools packs drivers, and ADRENOTOOLS the folder of
# libadrenotools built for Android that it loads drivers with
# (lib/libadrenotools.a and liblinkernsbypass.a, and
# hooks/arm64-v8a/libhook_impl.so and libmain_hook.so).
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
out="$repo/build" test=0 abi=arm64-v8a
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="$(realpath -m "$2")"; shift 2 ;;
        --test) test=1; shift ;;
        --32bit) abi=armeabi-v7a; shift ;;
        -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
        *) echo "unknown option $1"; exit 2 ;;
    esac
done
engine=$(command -v podman || command -v docker) || { echo "the build needs podman or docker"; exit 1; }
image=pocket-native-android:$(sha256sum "$repo/scripts/android/Containerfile" | cut -c1-12)
if ! "$engine" image inspect "$image" >/dev/null 2>&1; then
    echo "== making the Android build container, once (the NDK is about 1 GB)"
    "$engine" build -f "$repo/scripts/android/Containerfile" -t "$image" "$repo/scripts/android"
fi
mkdir -p "$out/.work-android"
llvm=$(sed -n 's/.*String LLVM = "\(.*\)";/\1/p' "$repo/android/app/java/io/github/pocketnative/Builder.java")
if [ "$abi" = armeabi-v7a ]; then
    pack="llvm-$llvm-android-armv7.tar.zst"
    src="${LLVM_PACK32:-$repo/toolchain/$pack}"
    [ -f "$src" ] && [ -f "$src.sha256" ] || { echo "Run bash kit/build-llvm.sh toolchain android32 first, or set LLVM_PACK32 to the pack with its .sha256"; exit 2; }
    [ "$(sha256sum "$src" | cut -c1-64)" = "$(head -c64 "$src.sha256")" ] || { echo "wrong ARMv7 compiler checksum"; exit 2; }
    cp "$src" "$out/.work-android/$pack"
    cp "$src.sha256" "$out/.work-android/$pack.sha256"
    user=(--user "$(id -u):$(id -g)")
    [ "$(basename "$engine")" = podman ] && user=(--userns=keep-id)
    mounts=(-v "$repo:/src:ro" -v "$out/.work-android:/work" -v "$out:/out")
    if [ $test = 1 ]; then
        args=(/out/pocket-native-32bit-test.apk /work/test.keystore io.github.pocketnative.test armeabi-v7a)
    else
        [ -n "${KEYSTORE:-}" ] && [ -f "$KEYSTORE" ] || { echo "KEYSTORE names the release keystore; --test builds without it"; exit 2; }
        mounts+=(-v "$(dirname "$(realpath "$KEYSTORE")"):/keys")
        args=(/out/pocket-native-32bit.apk "/keys/$(basename "$KEYSTORE")" io.github.pocketnative armeabi-v7a)
    fi
    "$engine" run --rm "${user[@]}" "${mounts[@]}" -e CARGO_HOME=/work/cargo -e CARGO_TARGET_DIR=/work/target -e HOME=/work \
        -e KEYSTORE_PASS="${KEYSTORE_PASS:-android}" "$image" bash /src/scripts/android/inside.sh "${args[@]}"
    echo "== $out/$(basename "${args[0]}")"
    exit 0
fi
sum=$(sed -n 's/.*LLVM_SHA256 = "\(.*\)";/\1/p' "$repo/android/app/java/io/github/pocketnative/Builder.java")
[ -n "${LLVM_PACK:-}" ] && [ -f "$LLVM_PACK" ] || { echo "LLVM_PACK names llvm-$llvm-android.tar.zst, which kit/build-llvm.sh android makes"; exit 2; }
[ "$(sha256sum "$LLVM_PACK" | cut -c1-64)" = "$sum" ] || { echo "$LLVM_PACK isn't the compiler Builder.java expects (LLVM_SHA256)"; exit 2; }
cp "$LLVM_PACK" "$out/.work-android/llvm-$llvm-android.tar.zst"
drivers="$repo/android/app/java/io/github/pocketnative/Drivers.java"
turnip=$(sed -n 's/.*String TURNIP = "\(.*\)";/\1/p' "$drivers")
sum=$(sed -n 's/.*TURNIP_SHA256 = "\(.*\)";/\1/p' "$drivers")
[ -n "${TURNIP_PACK:-}" ] && [ -f "$TURNIP_PACK" ] || { echo "TURNIP_PACK names pocket-native-turnip-$turnip.zip, which kit/build-turnip.sh makes"; exit 2; }
[ "$(sha256sum "$TURNIP_PACK" | cut -c1-64)" = "$sum" ] || { echo "$TURNIP_PACK isn't the Turnip Drivers.java expects (TURNIP_SHA256)"; exit 2; }
cp "$TURNIP_PACK" "$out/.work-android/turnip.zip"
[ -n "${ADRENOTOOLS:-}" ] && [ -f "$ADRENOTOOLS/lib/libadrenotools.a" ] && [ -f "$ADRENOTOOLS/hooks/arm64-v8a/libmain_hook.so" ] || { echo "ADRENOTOOLS names libadrenotools' folder from kit/build-turnip.sh"; exit 2; }
rm -rf "${out:?}/.work-android/adrenotools"
mkdir -p "$out/.work-android/adrenotools"
cp -r "$ADRENOTOOLS/lib" "$ADRENOTOOLS/hooks" "$out/.work-android/adrenotools/"
user=(--user "$(id -u):$(id -g)")
[ "$(basename "$engine")" = podman ] && user=(--userns=keep-id)
mounts=(-v "$repo:/src:ro" -v "$out/.work-android:/work" -v "$out:/out")
if [ $test = 1 ]; then
    args=(/out/pocket-native-test.apk /work/test.keystore io.github.pocketnative.test)
else
    [ -n "${KEYSTORE:-}" ] && [ -f "$KEYSTORE" ] || { echo "KEYSTORE names the release keystore; --test builds without it"; exit 2; }
    mounts+=(-v "$(dirname "$(realpath "$KEYSTORE")"):/keys")
    args=(/out/pocket-native.apk "/keys/$(basename "$KEYSTORE")")
fi
"$engine" run --rm "${user[@]}" "${mounts[@]}" -e CARGO_HOME=/work/cargo -e CARGO_TARGET_DIR=/work/target -e HOME=/work \
    -e KEYSTORE_PASS="${KEYSTORE_PASS:-android}" "$image" bash /src/scripts/android/inside.sh "${args[@]}"
echo "== $out/$(basename "${args[0]}")"
