# Trail Field

Export the SDK from the MapGyver build under test and pack the fixture with
the public Golden CLI.

```powershell
MapGyver.exe --export-extension-sdk ./host-sdk
golden_extension pack apps/mapgyver/tests/fixtures/extensions/trail-field --host ./host-sdk/sdk.json --out ./trail-field.golden-extension
```

Set `MAPGYVER_TEST_BINARY` to the bundled Windows app. The desktop test
installs the archive in an isolated profile, grants GPU execution and the
editor's Command scope in Extension Manager, then samples the actual GPU
output during pen input, Sequence scrubbing, and playback.

```powershell
node apps/mapgyver/tests/browser/trail-field.mjs ./trail-field.golden-extension ./evidence
```
