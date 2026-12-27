#!/usr/bin/env bash
set -euo pipefail

archive=$(realpath "$1")
image=$2
node=$(realpath "$(command -v node)")
tests=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)

sdk_args=()
if [[ $# -ge 3 ]]; then
    author_tool=$(realpath "$3")
    mkdir -p "$4"
    sdk_args=(-v "$author_tool:/author-tool:ro" -v "$(realpath "$4"):/sdk-evidence")
fi

mirror_args=()
if [[ $image == ubuntu:24.04 && -n ${MAPGYVER_UBUNTU_APT_MIRRORS:-} ]]; then
    mirror_args=(-v "$(realpath "$MAPGYVER_UBUNTU_APT_MIRRORS"):/etc/apt/mapgyver-mirrors.txt:ro")
fi

docker run --rm -i "${mirror_args[@]}" "${sdk_args[@]}" \
    -e MAPGYVER_PACKAGE_QUALIFICATION="${MAPGYVER_PACKAGE_QUALIFICATION:-true}" \
    -e MAPGYVER_NATIVE_ARMHF="${MAPGYVER_NATIVE_ARMHF:-false}" \
    -v "$archive:/tmp/mapgyver.deb:ro" \
    -v "$node:/usr/local/bin/node:ro" \
    -v "$tests:/tests:ro" \
    "$image" bash -se <<'CONTAINER'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

archive=/tmp/mapgyver.deb
architecture=$(dpkg-deb -f "$archive" Architecture)
cross_arch_packages=()
if [[ $architecture != "$(dpkg --print-architecture)" ]]; then
    test "$architecture" = armhf
    dpkg --add-architecture armhf
    cross_arch_packages=(libatomic1)
    if [[ $MAPGYVER_NATIVE_ARMHF != true ]]; then
        cross_arch_packages+=(qemu-user)
    fi
fi
apt_retries=2
if [[ -s /etc/apt/mapgyver-mirrors.txt ]]; then
    # Reuse the hosted runner's Ubuntu mirror order while retaining the image's archive keyring.
    sed -i 's|^URIs: .*|URIs: mirror+file:/etc/apt/mapgyver-mirrors.txt|' /etc/apt/sources.list.d/ubuntu.sources
    apt_retries=0
fi
apt_network=(-o Acquire::http::Timeout=15 -o Acquire::https::Timeout=15 -o "Acquire::Retries=$apt_retries")
printf 'Refreshing package indexes for %s\n' "$(dpkg --print-architecture)"
apt-get "${apt_network[@]}" -o APT::Update::Error-Mode=any update
printf 'Installing MapGyver and its runtime dependencies\n'
apt-get "${apt_network[@]}" -o Dpkg::Use-Pty=0 install -y --no-install-recommends "$archive" "${cross_arch_packages[@]}"

package=$(dpkg-deb -f "$archive" Package)
test "$(dpkg-query -W -f '${db:Status-Status}' "$package")" = installed
binary=/usr/bin/mapgyver2
test -x "$binary"
test -f "/usr/share/doc/$package/copyright"
desktop=$(dpkg-query -L "$package" | awk '/^\/usr\/share\/applications\/.*\.desktop$/')
grep -Fx 'Exec=mapgyver2' "$desktop"

test_binary=$binary
ffmpeg=(/usr/bin/ffmpeg)
sdk_graphics=()
if [[ -d /author-tool ]]; then
    sdk_graphics=("mesa-vulkan-drivers:$architecture")
fi
if [[ ${#cross_arch_packages[@]} -ne 0 && $MAPGYVER_NATIVE_ARMHF == true ]]; then
    printf 'Checking the ARMv7 package with native execution\n'
    linkage=$(LD_TRACE_LOADED_OBJECTS=1 LD_WARN=1 LD_BIND_NOW=1 "$binary" 2>&1)
elif [[ ${#cross_arch_packages[@]} -ne 0 ]]; then
    # Keep software rendering from monopolizing the emulated process on a shared runner.
    export LP_NUM_THREADS=2
    export MAPGYVER_TEST_PREVIEW_TIMEOUT_MS=90000
    # Ask the armhf linker to trace dependencies and resolve relocations under QEMU.
    linkage=$(qemu-arm -E LD_TRACE_LOADED_OBJECTS=1 -E LD_WARN=1 -E LD_BIND_NOW=1 "$binary" 2>&1)
    test_binary=/tmp/mapgyver2-armhf
    printf '#!/bin/sh\nexec qemu-arm /usr/bin/mapgyver2 "$@"\n' > "$test_binary"
    chmod +x "$test_binary"
    if [[ $(dpkg-query -W -f '${Architecture}' ffmpeg) == armhf ]]; then
        ffmpeg=("$(command -v qemu-arm)" /usr/bin/ffmpeg)
    fi
else
    linkage=$(ldd -r "$binary" 2>&1)
fi
if [[ ${#sdk_graphics[@]} -ne 0 ]]; then
    apt-get "${apt_network[@]}" -o Dpkg::Use-Pty=0 install -y --no-install-recommends "${sdk_graphics[@]}"
fi
if grep -E 'not found|undefined symbol' <<< "$linkage"; then
    exit 1
fi
node /tests/package/recorder-encoders.mjs "${ffmpeg[@]}"
node /tests/package/startup.mjs "$test_binary"
if [[ $MAPGYVER_PACKAGE_QUALIFICATION == true ]]; then
    MAPGYVER_TEST_BINARY="$test_binary" node /tests/headless/media.mjs
fi
if [[ -d /author-tool ]]; then
    # Keep the author tool native to the test machine when the installed app uses QEMU.
    printf '#!/bin/sh\nexec' > /tmp/qualification-ffmpeg
    printf ' %s' "${ffmpeg[@]}" >> /tmp/qualification-ffmpeg
    printf ' "$@"\n' >> /tmp/qualification-ffmpeg
    chmod +x /tmp/qualification-ffmpeg
    # Keep application data on the installed system's filesystem, then export the evidence.
    sdk_output=$(mktemp -d)
    status=0
    MAPGYVER_TEST_FFMPEG=/tmp/qualification-ffmpeg \
        node /tests/package/extension-sdk.mjs "$test_binary" /author-tool "$sdk_output/sdk" "$binary" || status=$?
    if [[ -d "$sdk_output/sdk" ]]; then
        cp -a "$sdk_output/sdk" /sdk-evidence/
        chown -R "$(stat -c '%u:%g' /sdk-evidence)" /sdk-evidence/sdk
    fi
    exit "$status"
fi
CONTAINER
