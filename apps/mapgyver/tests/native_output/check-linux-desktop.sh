#!/usr/bin/env bash
set -euo pipefail

archive=$(realpath "$1")
image=$2
node=$(realpath "$(command -v node)")
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)

docker run --rm -i \
    -v "$archive:/tmp/mapgyver.deb:ro" \
    -v "$node:/usr/local/bin/node:ro" \
    -v "$root:/workbench:ro" \
    "$image" bash -se <<'CONTAINER'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

archive=/tmp/mapgyver.deb
architecture=$(dpkg-deb -f "$archive" Architecture)
graphics=(mesa-vulkan-drivers)
wayland_icd=''
if [[ $architecture != "$(dpkg --print-architecture)" ]]; then
    dpkg --add-architecture "$architecture"
    graphics+=("mesa-vulkan-drivers:$architecture")
fi
if [[ $architecture == armhf ]] && (. /etc/os-release; [[ $ID == debian && $VERSION_CODENAME == trixie ]]); then
    # Trixie's ARMv7 lavapipe aborts in the qualification container's Vulkan cube.
    # Keep the compatible test driver separate from the app and its X11 checks.
    printf 'deb [arch=armhf] http://deb.debian.org/debian bookworm main\n' \
        > /etc/apt/sources.list.d/bookworm-armhf.list
    wayland_icd=/tmp/mapgyver-armhf-vulkan/lavapipe.json
fi
apt-get -qq update
apt-get -qq install -y --no-install-recommends \
    "$archive" libatomic1 "${graphics[@]}" ffmpeg python3 dbus-daemon \
    xvfb xauth x11-utils xdotool xserver-xorg-core xserver-xorg-video-dummy x11-xserver-utils \
    weston sway grim

if [[ -n "$wayland_icd" ]]; then
    apt-get -qq install -y --no-install-recommends libllvm15:armhf/bookworm
    vendor=$(dirname "$wayland_icd")
    mkdir "$vendor"
    (
        cd "$vendor"
        apt-get download 'mesa-vulkan-drivers:armhf=22.3.6-1+deb12u2'
        dpkg-deb -x mesa-vulkan-drivers_*_armhf.deb .
    )
    node - "$vendor" "$wayland_icd" <<'JS'
const { readFileSync, writeFileSync } = require('node:fs');
const [vendor, output] = process.argv.slice(2);
const icd = JSON.parse(readFileSync(`${vendor}/usr/share/vulkan/icd.d/lvp_icd.armv8l.json`));
icd.ICD.library_path = `${vendor}/usr/lib/arm-linux-gnueabihf/libvulkan_lvp.so`;
writeFileSync(output, JSON.stringify(icd));
JS
fi

cd /workbench
export PLAYWRIGHT_BROWSERS_PATH=/opt/playwright
# A mirror can drop the indexed package version during an Ubuntu update.
# Each install-deps attempt refreshes APT metadata before installing packages.
for attempt in 1 2 3; do
    if node node_modules/playwright-core/cli.js install-deps chromium-headless-shell; then
        break
    fi
    if [[ $attempt -eq 3 ]]; then
        exit 1
    fi
    printf 'Retrying Playwright system dependencies after attempt %s\n' "$attempt" >&2
    sleep "$((attempt * 15))"
done
node node_modules/playwright-core/cli.js install --only-shell chromium
useradd --create-home mapgyver-qa
# WebKit and the display servers run as an ordinary desktop user.
desktop_timeout_ms=12000
if [[ $architecture != "$(dpkg --print-architecture)" ]]; then
    desktop_timeout_ms=120000
    # Match the software renderer's worker count in the emulated SDK and Previs checks.
    export LP_NUM_THREADS=2
fi
runuser -u mapgyver-qa -- env MAPGYVER_TEST_BINARY=/usr/bin/mapgyver2 \
    MAPGYVER_NATIVE_DESKTOP_TIMEOUT_MS="$desktop_timeout_ms" \
    MAPGYVER_TEST_WAYLAND_ICD="$wayland_icd" bash -se <<'DESKTOP'
set -euo pipefail
printf '\nVerifying the native X11 workbench\n'
GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 xvfb-run -a \
    node apps/mapgyver/tests/native_output/desktop-readiness.mjs

printf '\nVerifying media and Screen Warping\n'
node apps/mapgyver/tests/browser/portable-preview.mjs

printf '\nVerifying X11 Rectangle and Fullscreen output\n'
GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 xvfb-run -a -s '-screen 0 1280x1024x24' \
    node apps/mapgyver/tests/browser/portable-rectangle.mjs

if [[ $(dpkg-deb -f /tmp/mapgyver.deb Architecture) != armhf ]]; then
    package=$(dpkg-deb -f /tmp/mapgyver.deb Package)
    MAPGYVER_PARTICLE_EXAMPLE=$(dpkg-query -L "$package" | awk '/\/examples\/particle-spirals\.mapgyver$/')
    test -f "$MAPGYVER_PARTICLE_EXAMPLE"
    export MAPGYVER_PARTICLE_EXAMPLE
    printf '\nVerifying installed particle output on X11 and Wayland\n'
    GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 xvfb-run -a -s '-screen 0 1280x1024x24' \
        node apps/mapgyver/tests/headless/portable-particle.mjs --desktop --native-output=x11
    xvfb-run -a -s '-screen 0 2560x1200x24' \
        bash apps/mapgyver/tests/native_output/check-wayland-output.sh 1 1 \
        node apps/mapgyver/tests/headless/portable-particle.mjs --desktop --native-output=wayland
fi

printf '\nVerifying XRandR output recovery\n'
bash apps/mapgyver/tests/native_output/check-x11-recovery.sh

wayland_env=()
if [[ -n "$MAPGYVER_TEST_WAYLAND_ICD" ]]; then
    # Qualify the Vulkan window path with the compatible driver in this fixture.
    wayland_env=(VK_DRIVER_FILES="$MAPGYVER_TEST_WAYLAND_ICD" __EGL_VENDOR_LIBRARY_FILENAMES=/dev/null)
fi
for scales in 1,1 2,2 1,2 2,1; do
    printf '\nVerifying Wayland output at scales %s\n' "$scales"
    env "${wayland_env[@]}" xvfb-run -a -s '-screen 0 2560x1200x24' \
        bash apps/mapgyver/tests/native_output/check-wayland-output.sh "${scales%,*}" "${scales#*,}"
done

printf '\nVerifying Wayland output recovery\n'
env "${wayland_env[@]}" bash apps/mapgyver/tests/native_output/check-wayland-recovery.sh
DESKTOP
CONTAINER
