#!/usr/bin/env bash
set -euo pipefail

if [[ $(uname -s) != Darwin ]]; then
    echo "Build the macOS FFmpeg SDK on a Mac." >&2
    exit 1
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
manifest="$here/source-build.json"
architecture=$(uname -m)
minimum_macos=13.0
if [[ ${1:-} == --minimum-macos ]]; then
    printf '%s\n' "$minimum_macos"
    exit
fi

apple_sdk=$(xcrun --show-sdk-version)
compiler=$(xcrun clang --version)
assembler=
if [[ "$architecture" == x86_64 ]]; then assembler=$(nasm -v); fi
key=$(
    {
        printf '%s\n' "$architecture" "$minimum_macos" "$apple_sdk" "$compiler" "$assembler"
        shasum -a 256 "$manifest" "$here/prepare-macos.sh" | awk '{print $1}'
    } | shasum -a 256 | awk '{print $1}'
)
if [[ ${1:-} == --cache-key ]]; then
    printf '%s\n' "$key"
    exit
fi

cache=${MAPGYVER_MACOS_FFMPEG_CACHE:-"$root/target/mapgyver-ffmpeg-macos"}
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
stage="$cache/$key"

ready() {
    local component
    local libraries
    [[ -s "$stage/COPYING.LGPLv3" ]] || return 1
    for component in avcodec avformat avutil swresample swscale; do
        [[ -s "$stage/include/lib$component/$component.h" && -s "$stage/lib/lib$component.dylib" ]] || return 1
        libraries=("$stage/frameworks/lib$component."*.dylib)
        [[ ${#libraries[@]} == 1 && -s "${libraries[0]}" ]] || return 1
    done
}

pin() {
    node -p 'require(process.argv[1]).ffmpeg[process.argv[2]]' "$manifest" "$1"
}

if ! ready; then
    work=$(mktemp -d "$cache/.ffmpeg.XXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    (
        archive="$work/ffmpeg.tar.gz"
        curl --fail --location --retry 3 --max-time 120 --output "$archive" "$(pin url)"
        printf '%s  %s\n' "$(pin sha256)" "$archive" | shasum -a 256 -c -
        tar -xzf "$archive" -C "$work"
        source="$work/$(pin root)"
        # A local SDK cache can live inside this Git checkout. Never use its
        # tags to identify the FFmpeg source version.
        printf '%s\n' "$(pin version)" > "$source/VERSION"
        mkdir "$work/build"
        cd "$work/build"
        export MACOSX_DEPLOYMENT_TARGET="$minimum_macos"
        "$source/configure" \
            --prefix="$stage" \
            --install-name-dir=@rpath \
            --extra-version="mapgyver-$(pin commit | cut -c1-10)" \
            --disable-autodetect --disable-gpl --disable-nonfree --enable-version3 \
            --enable-shared --disable-static --disable-debug --disable-doc \
            --disable-programs --disable-encoders --disable-avdevice --disable-avfilter \
            --disable-network
        make -s -j "$(sysctl -n hw.logicalcpu)"
        make -s install DESTDIR="$work/stage"
        installed="$work/stage$stage"
        cp "$source/COPYING.LGPLv3" "$installed/"
        # Stage each real dylib under its Mach-O install name, not a symlink.
        mkdir "$installed/frameworks"
        for component in avcodec avformat avutil swresample swscale; do
            library="$installed/lib/lib$component.dylib"
            name=$(otool -D "$library" | sed -n 's|^@rpath/\(lib[^/]*\.dylib\)$|\1|p')
            [[ "$name" = "lib$component."*.dylib ]]
            cp -L "$library" "$installed/frameworks/$name"
        done
    ) >&2
    if ! ready; then
        if [[ -e "$stage" ]]; then mv "$stage" "$work/incomplete-sdk"; fi
        mv "$work/stage$stage" "$stage"
    fi
    ready
fi

printf '%s\n' "$stage"
