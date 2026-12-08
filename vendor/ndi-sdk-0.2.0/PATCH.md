# MapGyver build-only patch

Source is the crates.io `ndi-sdk` 0.2.0 archive from upstream commit
`7e33244732aa7a0caa8368044e48a44ed64df835`,
SHA-256 `8ae7a32a4a4f993f36476526696e33c867750c0d7cb77c691a72952f85f1e957`.
The root Cargo patch replaces the registry crate at the same version. The
runtime code and SDK headers are unmodified. See the upstream README and
vendored notices for licensing.

The only code change filters bindgen callbacks for generated header paths
under its own output directory and watches the original vendored headers.
Keep this patch until a compatible upstream release carries the fix.
