# Extension release SDK

The standalone [MapGyver Extension SDK](https://github.com/Golden-Geek/MapGyverExtensionSDK)
provides a GitHub template and reusable package and release workflows. Pin its
workflow to a commit to use the host export checked in at that same commit.

To update the standalone snapshot, run `MapGyver2.exe --export-extension-sdk <new-directory>`
on the released host, copy the exported files into the SDK repository's
`host-sdk/`, and verify packaging and installation before updating callers' pins.

The original MapGyver2 workflow pins use the local snapshot from the Windows
x64 build at `1d40472422c55d2c7c6c5ca46d97ed75b37286ee`. [Windows installer qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/51177460600)
