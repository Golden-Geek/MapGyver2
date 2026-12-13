#!/usr/bin/env bash
set -euo pipefail

bundle=$(cd "$1" && pwd)
architecture=$2
contents="$bundle/Contents"
frameworks="$contents/Frameworks"
name=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$contents/Info.plist")
binary="$contents/MacOS/$name"
encoder="$contents/MacOS/mapgyver-ffmpeg"
[[ -x "$binary" && -x "$encoder" ]]
libraries=("$frameworks/"*.dylib)
[[ ${#libraries[@]} -eq 6 ]]
for item in "$binary" "$encoder" "${libraries[@]}"; do
    [[ $(lipo -archs "$item") = "$architecture" ]]
    links=$(otool -L "$item" | awk 'NR > 1 {print $1}')
    while IFS= read -r link; do
        case "$link" in
            /System/Library/*|/usr/lib/*) ;;
            @rpath/lib*.dylib)
                [[ -f "$frameworks/${link#@rpath/}" ]] ;;
            *)
                echo "$item references unexpected library $link" >&2
                exit 1 ;;
        esac
    done <<< "$links"
    while IFS= read -r rpath; do
        [[ "$rpath" = "" || "$rpath" = '@executable_path/../Frameworks' ]]
    done < <(otool -l "$item" | awk '$1 == "cmd" && $2 == "LC_RPATH" { getline; getline; print $2 }')
done
[[ $(otool -L "$binary") = *'@rpath/libavcodec.'* ]]
[[ $(otool -L "$encoder") = *'@rpath/libavcodec.'* ]]
[[ -f "$contents/Resources/licenses/video/FFmpeg-GPL-3.0.txt" ]]
codesign --verify --deep --strict "$bundle"
node "$(dirname "${BASH_SOURCE[0]}")/../package/recorder-encoders.mjs" "$encoder" >&2
printf '%s\n' "$binary"
