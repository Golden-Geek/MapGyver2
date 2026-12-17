# Pointer Lamp

This package draws a spot using the authored **Light Color** in **Media
Parameters → Appearance**. Open **Aim Lamp** from the media row and hold the
pointer in the viewport to aim it.

Pack it using the same exported SDK and run it using the same host binary as
[Trail Field](../trail-field/README.md). The spot uses its own shader and GPU
resource table. Its editor supplies one pointer input and the program reads a
color from a nested authored folder.

```powershell
golden_extension pack apps/mapgyver/tests/fixtures/extensions/pointer-lamp --host ./host-sdk/sdk.json --out ./pointer-lamp.golden-extension
node apps/mapgyver/tests/browser/pointer-lamp.mjs ./pointer-lamp.golden-extension
```
