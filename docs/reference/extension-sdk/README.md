# Extension release SDK

The tag workflow uses the checked-in export from the Windows x64 MapGyver build at `1d40472422c55d2c7c6c5ca46d97ed75b37286ee`. That host advertises the 3D geometry, GPU compute, and scene sprites contracts used by Previs, Slime, and Point Cloud. [Windows installer qualification run](https://github.com/Golden-Geek/MapGyver2/actions/runs/51177460600)

To target updated contracts, run `MapGyver2.exe --export-extension-sdk <new-directory>` on a qualified host, copy its `sdk.json` here, and update the extension workflow pins to that MapGyver2 commit.
