#!/usr/bin/env bash
set -euo pipefail

architecture=$1
directory=$2
case "$architecture" in
    arm64)
        platform=darwin-arm64
        ffmpeg_sha=8923876afa8db5585022d7860ec7e589af192f441c56793971276d450ed3bbfa
        ffprobe_sha=d986a8ec7b030899fe66a8a288ed809a3543338705a3ce178cfb85869c5d80be
        ;;
    x86_64)
        platform=darwin-x64
        ffmpeg_sha=929b375c1182d956c51f7ac25e0b2b0411fb01f6f407aa15c9758efeb4242106
        ffprobe_sha=d4da574d6e2e197bd259b47d69cf262df9e312af24ad960444f6d806d3d4c186
        ;;
    *)
        printf 'Unsupported macOS test architecture %s\n' "$architecture" >&2
        exit 1
        ;;
esac

mkdir -p "$directory"
release=https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1
download() {
    local command=$1 digest=$2 archive="$directory/$1-$platform.gz"
    curl --fail --location --retry 3 --max-time 120 --output "$archive" "$release/$command-$platform.gz"
    printf '%s  %s\n' "$digest" "$archive" | shasum -a 256 -c -
    gzip -dc "$archive" > "$directory/$command"
    chmod +x "$directory/$command"
}
download ffmpeg "$ffmpeg_sha"
download ffprobe "$ffprobe_sha"
