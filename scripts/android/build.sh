#!/bin/bash
# build.sh [--out dir] [--test] [--32bit]: builds Pocket Native's Android
# app, pocket-native.apk in the output directory (build/ by default), inside
# a container (podman or docker). --test makes io.github.pocketnative.test,
# signed with a test key, which installs beside the real app. --32bit builds
# armeabi-v7a, for a 32-bit device, whose games have to be built for too,
# with RECOMP_FASTMEM as on any other host, the view on a 32-bit one being
# the guest's low 1 GiB. The real app is signed with the keystore in
# KEYSTORE (its password in KEYSTORE_PASS), kept by whoever releases it.
# LLVM_ZIP names the compiler the app builds games with,
# llvm-<version>-android.zip from kit/build-llvm.sh, packed in it.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
out="$repo/build" test=0 abi=arm64-v8a
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="$(realpath -m "$2")"; shift 2 ;;
        --test) test=1; shift ;;
        --32bit) abi=armeabi-v7a; shift ;;
        -h|--help) sed -n '2,11p' "$0"; exit 0 ;;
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
llvm=$(sed -n 's/.*String LLVM = "\(.*\)";/\1/p' "$repo/scripts/android/java/io/github/pocketnative/Builder.java")
sum=$(sed -n 's/.*LLVM_SHA256 = "\(.*\)";/\1/p' "$repo/scripts/android/java/io/github/pocketnative/Builder.java")
if [ "$abi" = armeabi-v7a ]; then
    asset="llvm-$llvm-android-armv7.zip"
    made="kit/build-llvm.sh android32"
else
    asset="llvm-$llvm-android.zip"
    made="kit/build-llvm.sh android"
fi
[ -n "${LLVM_ZIP:-}" ] && [ -f "$LLVM_ZIP" ] || { echo "LLVM_ZIP names $asset, which $made makes"; exit 2; }
if [ "$abi" = armeabi-v7a ]; then
    # the armv7 compiler is built with the APK that carries it, so its hash
    # comes from the file that build wrote beside it, and goes in the app too
    [ -f "$LLVM_ZIP.sha256" ] || { echo "$(basename "$LLVM_ZIP").sha256, which $made writes, is missing"; exit 2; }
    [ "$(sha256sum "$LLVM_ZIP" | cut -c1-64)" = "$(cut -c1-64 "$LLVM_ZIP.sha256")" ] || { echo "$LLVM_ZIP isn't the compiler its .sha256 is for"; exit 2; }
    cp "$LLVM_ZIP.sha256" "$out/.work-android/$asset.sha256"
else
    [ "$(sha256sum "$LLVM_ZIP" | cut -c1-64)" = "$sum" ] || { echo "$LLVM_ZIP isn't the compiler Builder.java expects (LLVM_SHA256)"; exit 2; }
fi
cp "$LLVM_ZIP" "$out/.work-android/$asset"
user=(--user "$(id -u):$(id -g)")
[ "$(basename "$engine")" = podman ] && user=(--userns=keep-id)
mounts=(-v "$repo:/src:ro" -v "$out/.work-android:/work" -v "$out:/out")
if [ $test = 1 ]; then
    name=pocket-native-test.apk
    [ "$abi" = armeabi-v7a ] && name=pocket-native-32bit-test.apk
    args=("/out/$name" /work/test.keystore io.github.pocketnative.test "$abi")
else
    [ -n "${KEYSTORE:-}" ] && [ -f "$KEYSTORE" ] || { echo "KEYSTORE names the release keystore; --test builds without it"; exit 2; }
    mounts+=(-v "$(dirname "$(realpath "$KEYSTORE")"):/keys")
    args=(/out/pocket-native.apk "/keys/$(basename "$KEYSTORE")" io.github.pocketnative "$abi")
fi
"$engine" run --rm "${user[@]}" "${mounts[@]}" -e CARGO_HOME=/work/cargo -e CARGO_TARGET_DIR=/work/target -e HOME=/work \
    -e KEYSTORE_PASS="${KEYSTORE_PASS:-android}" "$image" bash /src/scripts/android/inside.sh "${args[@]}"
echo "== $out/$(basename "${args[0]}")"
