# Golden Extension Library

Browse the [Golden Extension Library](https://golden-geek.github.io/GoldenExtensionLibrary/)
to filter by app and category, inspect versions, or download a package. **Open in
MapGyver** opens the desktop extension manager to review the selected GitHub release.
The installed app registers the `mapgyver:` protocol.

In MapGyver, open **Manage Extensions → Available**, select a release and choose
**Review install**. The app filters the shared catalog by the publisher’s app
declaration and the current host capabilities. **Install from Git URL → Browse
releases** lists published SemVer tags with prebuilt archives. A Git-installed
package also offers **Browse repository versions** in its installed details.
Available repository updates appear in the workbench header and Logger.

Review the origin, version, digest and requested permissions for each package.
**Install and enable** applies the reviewed set. Listing or opening a package
grants it no permissions.

## Publication

Proposals, maintainer review and signed publication live in the
[shared library repository](https://github.com/Golden-Geek/GoldenExtensionLibrary).
Its README covers author compatibility declarations, GitHub Issues email
notifications, release verification, withdrawal and signing.

MapGyver embeds a [signed library seed](../../catalog/library-seed.json) and
[trusted public keys](../../catalog/ed25519.pub). Update the seed from the verified
[shared endpoint](https://golden-geek.github.io/GoldenExtensionLibrary/catalog/v1.json)
and qualify it against the current host. The last verified snapshot remains
available when refresh fails. A stale list remains usable offline, and acquiring
an archive missing locally requires access to the release source.

Older MapGyver builds fetch the [legacy MapGyver catalog](../../catalog/v1.json).
Its registry and release tooling describe that published feed, which has a
separate cache and publication sequence. New shared
registrations and app declarations go through the library repository.
