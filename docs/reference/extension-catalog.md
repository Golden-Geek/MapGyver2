# Official extension catalog

Open **Manage Extensions → Available**, select a release and choose **Review install**.
Review the origin, version, digest and requested permissions for each package.
Only **Install and enable** applies the reviewed set. Listing a package grants it
no permissions. The runtime feature catalog only exposes approved, active providers.

The host embeds [a signed seed](../../catalog/v1.json) and
[trusted public keys](../../catalog/ed25519.pub). Golden checks the signature at
startup, then checks the copy in the application data directory against the same
keys and the seed's sequence. The manager refreshes from the
[public endpoint](https://raw.githubusercontent.com/Golden-Geek/MapGyver2/main/catalog/v1.json).
An unavailable endpoint, expired response, invalid signature, rollback or conflicting
payload at the same sequence leaves the prior verified list available. A stale
list remains usable offline. Installing a missing archive requires access to its source.

## Register and maintain releases

MapGyver maintainers review [the registry](../../catalog/releases.json).
Confirm that the publisher controls the GitHub repository and package ID, has
distribution rights and has published the reviewed version. Check its declared
capabilities, dependencies, platforms and permissions. Record the GitHub owner
as `publisher`, the repository name as `repository`, and the exact asset name
and independently checked SHA-256 for the public `v<version>` release.

Keep one registration per package ID and one release per version. Preserve the
publisher, repository, version, asset and digest once published. Publish fixes
as new versions. Set `withdrawn` to `true` to exclude a version permanently
from new selections. Leave the registration and release in the file even when
the asset has been removed. The signer can reuse its previous signed metadata.

## Publish an update

1. Start from the latest published `main`, keeping its signed seed in place.
   Edit the registry, increase `sequence` and set UTC `publishedAt` and
   `expiresAt` dates. Publish a new sequence before expiry even when the list
   is unchanged. The maximum lifetime is 180 days.
2. Use the pinned Node and Rust toolchains. Build the inspector and test the
   policy from the repository root.

   ```sh
   cargo build --manifest-path golden/Cargo.toml --locked -p golden_extensions --bin golden_extension_archive --target-dir golden/target
   node --test tools/release/tests/catalog.test.mjs
   ```

3. On the signing account, run `node tools/release/catalog.mjs sign`.
   The tool downloads each available archive from the registered release,
   checks the digest and uses Golden's inspector to match the ID and version.
   It verifies the new signature before replacing the seed.
4. Run `node tools/release/catalog.mjs verify` without the private key.
   This checks the signed payload byte for byte against the registry and
   inspected archives. Run the Windows checks in the
   [extension-catalog qualification job](../../.github/workflows/mapgyver-qualification.yml)
   on the candidate. Keep the desktop permission expectations in sync with
   the releases under test.
5. Publish the registry and signed seed together in one commit on `main`.
   Confirm the public endpoint serves the exact signed file after CDN caches
   refresh. Run the native desktop check with `MAPGYVER_TEST_LIVE_CATALOG=1`
   to verify cache replacement. The next host build embeds this same seed.

## Format and key custody

The envelope contains base64 `payload` and `signature` fields. The Ed25519
signature covers the exact decoded UTF-8 payload bytes. The JSON payload uses
`format` equal to `golden.catalog/1`, a positive `sequence`, Unix timestamps
in seconds and a `packages` array. Each entry binds `id`, `publisher` and the
canonical HTTPS `repository` to its `releases`. Each release includes the inspected
`manifest` with its requirements, artifact `url`, byte `size`, `sha256` and
`withdrawn` flag. The installation lock records the payload digest.

The Windows signing account stores its dedicated key under
`%LOCALAPPDATA%\Golden-Geek\MapGyverSigning\catalog-v1.dpapi` using current-user
DPAPI. Maintain a separately protected recovery copy of the signing key.
Copying the encrypted file alone to another account is insufficient. A managed
signer can supply DER PKCS#8 through standard input with `sign --stdin`.
Keep private material out of Git, logs, arguments and build jobs.

For a planned rotation, ship a host that trusts both public keys first, one
base64-encoded raw public key per line. Switch the signing key only after
clients have the new trust root. Retire the old key in a subsequent host
with a seed signed by the new key. A host that lacks the new key retains
its last verified snapshot until upgraded.
