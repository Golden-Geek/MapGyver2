# Extension release SDK

The standalone [MapGyver Extension SDK](https://github.com/Golden-Geek/MapGyverExtensionSDK)
provides a GitHub template and reusable package and release workflows. Pin its
workflow to a commit to use the host export checked in at that same commit.

## Keep the standalone SDK current

Review the SDK alongside any MapGyver change to public extension contracts,
SDK exports, or author tooling. Cover changes to the starter and reusable
workflows in the same work. Complete these steps for every MapGyver release,
including releases whose SDK export changes only in the build version.

1. Run `MapGyver2.exe --export-extension-sdk <new-directory>` on the exact released Windows x64 host. Sync the full export into `host-sdk/` in the standalone SDK repository and update its README to identify the MapGyver release.
2. Keep the reusable workflow and local setup instructions aligned with the Golden tooling verified for that snapshot. Package the starter against the export and smoke-test the archive on the same host.
3. Push the SDK update to its default branch and verify its hosted package check. Verify the advertised MapGyver version matches the released host before reporting the MapGyver release complete. Extension repositories can adopt the verified SDK commit when updating their pins.

The original MapGyver2 workflow pins use the local snapshot from the Windows
x64 build at `1d40472422c55d2c7c6c5ca46d97ed75b37286ee`. [Windows installer qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/51177460600)
