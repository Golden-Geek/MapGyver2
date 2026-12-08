## Open Media Transport (OMT)

Windows x64 native MapGyver can receive OMT Media and publish a composed Screen over OMT.

- In **Medias**, add **OMT**. The channel's **Sender** picker lists discovered names. Switch the media's sender selection to **Manual** to enter an exact name or `omt://host:port`.
- In a **Screen**, set **Target** to **OMT**. Set the size and frame rate as usual. Disable the **Sender name** parameter to publish as `MapGyver - <Screen name>`. OMT output requires at least 16 pixels per axis.
- These endpoints carry progressive video only. OMT Media can receive alpha. Screen output is opaque and composites transparency over black.

The Windows x64 packaging workflow stages the upstream OMT v1.0.0.19 C runtime and VMX codec with their license. For a build from source, put `libomt.dll` and `libvmx.dll` in an `omt` folder next to the executable, or run the staging helper and point MapGyver at its output:

```powershell
.\tools\mapgyver\omt\prepare-runtime.ps1
$env:MAPGYVER_OMT_RUNTIME_DIR = (Resolve-Path .\target\mapgyver-omt-runtime).Path
npm.cmd run run:mapgyver
```

[OMT SDK releases](https://github.com/openmediatransport/libomtnet/releases/tag/v1.0.0.19) · [Native round-trip test](../../apps/mapgyver/tests/browser/omt-roundtrip.mjs)
