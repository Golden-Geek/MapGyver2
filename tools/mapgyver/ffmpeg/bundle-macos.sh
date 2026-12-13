#!/usr/bin/env bash
set -euo pipefail

if [[ $(uname -s) != Darwin ]]; then
    echo "Build the macOS app bundle on a Mac." >&2
    exit 1
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
minimum_macos=$(bash "$here/prepare-macos.sh" --minimum-macos)
stage=$(bash "$here/prepare-macos.sh")

config=$(node --input-type=module - "$stage" "$here" "$minimum_macos" <<'JS'
import { readdirSync } from 'node:fs';
import { join } from 'node:path';

const [sdk, tools, minimumSystemVersion] = process.argv.slice(2);
const frameworks = join(sdk, 'frameworks');
const libraries = readdirSync(frameworks).sort().map((library) => join(frameworks, library));
const files = {
    'Resources/licenses/video/FFmpeg-GPL-3.0.txt': join(sdk, 'COPYING.GPLv3'),
    'Resources/licenses/video/source-build.json': join(tools, 'source-build.json'),
    'Resources/licenses/video/build-encoder-dependencies.py': join(tools, 'build-encoder-dependencies.py'),
    'Resources/licenses/video/prepare-macos.sh': join(tools, 'prepare-macos.sh'),
    'Resources/licenses/video/bundle-macos.sh': join(tools, 'bundle-macos.sh')
};
for (const name of readdirSync(join(sdk, 'notices'))) {
    files[`Resources/licenses/video/${name}`] = join(sdk, 'notices', name);
}
console.log(JSON.stringify({ bundle: {
    externalBin: [join(sdk, 'bin/mapgyver-ffmpeg')],
    macOS: { minimumSystemVersion, frameworks: libraries, files }
} }));
JS
)

cd "$root"
npm run build:mapgyver
cd "$root/apps/mapgyver"
export FFMPEG_DIR="$stage"
export APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"
GC_UI_ASSUME_BUILT=1 npm exec -- tauri build --bundles app --config "$config" "$@" -- --locked
