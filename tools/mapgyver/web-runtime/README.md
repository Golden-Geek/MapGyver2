# Web runtime packages

MapGyver embeds `pins.json` at build time and selects an entry by the exact Cargo target triple.
An entry describes an immutable HTTPS archive, its compressed size and SHA-256, the helper's
pipe protocol version, and the archive-relative executable. Release packages are optional
downloads started by Web playback or interaction. The archive is verified before extraction,
and a completed installation is reused from the per-user cache by digest.

Stage the platform helper and CEF resources using the Golden runtime packaging tools. Use
`golden/tools/web-runtime/pack.py --help` to make the archive and emit its catalog entry. Publish
the verified archive at its final HTTPS address before adding the entry to `pins.json`. For
qualification, `MAPGYVER_WEB_RUNTIME_MANIFEST` can designate an alternate catalog at build time.

For a Linux helper build, use the resolved CEF SDK directory and the compiled `golden-web-helper`
as inputs to `bash golden/tools/web-runtime/stage-linux.sh`. Use `golden-web-helper` as the archive's
executable. The linked helper resolves the packaged CEF library from its own directory.
CEF also uses the distro's NSS and NSPR libraries (`libnss3` and `libnspr4` on Debian and Ubuntu).

For macOS, stage a native helper and its matching CEF SDK with
`python3 golden/tools/web-runtime/stage-macos.py`. The archive executable is
`Golden Web Runtime.app/Contents/MacOS/Golden Web Runtime`. Pack Apple silicon and Intel
separately using `aarch64-apple-darwin` or `x86_64-apple-darwin` as the target.
Without a pin, a macOS development build looks under
`~/Library/Application Support/MapGyver2/web/runtime/development-v3` for the staged app.
[Runtime build and smoke checks](../../../golden/tools/web-runtime/README.md)

The shipped catalog is awaiting published runtime artifacts. Windows development builds can use
the separately staged helper under `%LOCALAPPDATA%\MapGyver2\web\runtime\development-v3`
when they have no pin for their target. The directory suffix corresponds to the helper protocol.
The helper's startup record reports `texture_input: true` when it supports **Texture Input**.
When updating a compatible Windows development build, stage the new `golden_web_runtime.dll`
with the matching CEF SDK and restart MapGyver to load it.
