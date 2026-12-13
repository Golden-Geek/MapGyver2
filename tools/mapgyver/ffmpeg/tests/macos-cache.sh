#!/usr/bin/env bash
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

scripts="$work/project/tools/mapgyver/ffmpeg"
mkdir -p "$scripts" "$work/bin" "$work/ffmpeg-fixture"
cp "$here/../prepare-macos.sh" "$scripts/"
export MAPGYVER_MACOS_FFMPEG_CACHE="$work/sdk-cache"
export MOCK_FFMPEG_ARCHIVE="$work/source.tar.gz"
export MOCK_FFMPEG_DOWNLOADS="$work/downloads"
export MOCK_MACOS_SDK_VERSION=15.0
export PATH="$work/bin:$PATH"

cat > "$work/ffmpeg-fixture/configure" <<'SH'
#!/usr/bin/env bash
set -eu
[[ "$(cat "$(dirname "$0")/VERSION")" == 9.0.2 ]]
if [[ ${MOCK_FFMPEG_CONFIGURE_FAIL:-} == 1 ]]; then
    mkdir -p ffbuild
    echo 'Fixture linker failure' > ffbuild/config.log
    exit 1
fi
printf '%s\n' "${1#--prefix=}" > prefix
SH
printf '%s\n' 'Fixture license' > "$work/ffmpeg-fixture/COPYING.GPLv3"
chmod +x "$work/ffmpeg-fixture/configure"
tar -czf "$MOCK_FFMPEG_ARCHIVE" -C "$work" ffmpeg-fixture
checksum=$(shasum -a 256 "$MOCK_FFMPEG_ARCHIVE" | awk '{print $1}')
printf '{"ffmpeg":{"url":"fixture","sha256":"%s","root":"ffmpeg-fixture","version":"9.0.2","commit":"0123456789abcdef"}}\n' \
    "$checksum" > "$scripts/source-build.json"

cat > "$work/bin/uname" <<'SH'
#!/usr/bin/env bash
case "$1" in
    -s) echo Darwin ;;
    -m) echo arm64 ;;
    *) exit 1 ;;
esac
SH
cat > "$work/bin/xcrun" <<'SH'
#!/usr/bin/env bash
case "$*" in
    --show-sdk-version) echo "$MOCK_MACOS_SDK_VERSION" ;;
    'clang --version') echo 'Fixture clang' ;;
    *) exit 1 ;;
esac
SH
cat > "$work/bin/curl" <<'SH'
#!/usr/bin/env bash
set -eu
while [[ "$1" != --output ]]; do shift; done
cp "$MOCK_FFMPEG_ARCHIVE" "$2"
printf 'download\n' >> "$MOCK_FFMPEG_DOWNLOADS"
SH
cat > "$work/bin/sysctl" <<'SH'
#!/usr/bin/env bash
echo 1
SH
cat > "$work/bin/python3" <<'SH'
#!/usr/bin/env bash
mkdir -p "$5/install/notices"
SH
touch "$scripts/build-encoder-dependencies.py"
cat > "$work/bin/make" <<'SH'
#!/usr/bin/env bash
set -eu
[[ "$2" == install ]] || exit 0
dest="${3#DESTDIR=}$(cat prefix)"
mkdir -p "$dest/lib" "$dest/bin"
printf 'executable\n' > "$dest/bin/ffmpeg"
chmod +x "$dest/bin/ffmpeg"
for library in avcodec avfilter avformat avutil swresample swscale; do
    mkdir -p "$dest/include/lib$library"
    printf 'header\n' > "$dest/include/lib$library/$library.h"
    printf 'library\n' > "$dest/lib/lib$library.dylib"
done
SH
cat > "$work/bin/otool" <<'SH'
#!/usr/bin/env bash
library=$(basename "$2" .dylib)
printf '%s:\n@rpath/%s.1.dylib\n' "$2" "$library"
SH
chmod +x "$work/bin/"*

prepare="$scripts/prepare-macos.sh"
key=$(bash "$prepare" --cache-key)
[[ "$key" =~ ^[0-9a-f]{64}$ && ! -e "$MOCK_FFMPEG_DOWNLOADS" ]]
stage=$(bash "$prepare")
[[ "$(basename "$stage")" == "$key" && -s "$stage/frameworks/libavcodec.1.dylib" ]]
[[ "$(bash "$prepare")" == "$stage" && $(wc -l < "$MOCK_FFMPEG_DOWNLOADS") -eq 1 ]]

rm "$stage/include/libavutil/avutil.h"
[[ "$(bash "$prepare")" == "$stage" && -s "$stage/include/libavutil/avutil.h" ]]
[[ $(wc -l < "$MOCK_FFMPEG_DOWNLOADS") -eq 2 ]]

rm "$stage/bin/mapgyver-ffmpeg-aarch64-apple-darwin"
[[ "$(bash "$prepare")" == "$stage" && -x "$stage/bin/mapgyver-ffmpeg-aarch64-apple-darwin" ]]
[[ $(wc -l < "$MOCK_FFMPEG_DOWNLOADS") -eq 3 ]]

export MOCK_MACOS_SDK_VERSION=15.1
[[ "$(bash "$prepare" --cache-key)" != "$key" ]]
if diagnostics=$(MOCK_FFMPEG_CONFIGURE_FAIL=1 bash "$prepare" 2>&1); then
    echo 'Expected configure to fail' >&2
    exit 1
fi
[[ "$diagnostics" == *'Fixture linker failure'* ]]
echo 'macOS SDK cache cold build, warm reuse, incomplete-stage repair, SDK invalidation and configure diagnostics pass'
