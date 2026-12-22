# Releasing Bearing

[Bearing guide](../README.md) · [Development](development.md) · [Release workflow](../../.github/workflows/release-bearing.yml) · [Signing](#signing-the-update-manifest)

Paths and commands below assume `horizons/` unless otherwise indicated.

## Prepare the release draft

1. Update the version in `Cargo.toml` and `crates/bearing-cli/Cargo.toml`, refresh
   `Cargo.lock` and write `.github/release-notes/v<version>.md` at the repository root.
2. Push the changes to `main` and wait for Bearing CI to finish. Confirm that
   **Verify Bearing release packages** produced the `bearing-release` artifact.
3. Tag that exact commit. For example, from a clean, up-to-date `main` checkout, run

```sh
git tag -a v0.1.0 -m "Bearing 0.1.0"
git push origin refs/tags/v0.1.0
```

The **Bearing release draft** workflow checks both package versions, finds
the successful push run for that commit on `main`, and verifies all five
packages against `SHA256SUMS.txt`. It creates an unpublished GitHub draft and compares
the uploaded asset names and SHA-256 digests with the local files.
Suffixes such as `-rc.1` mark a draft as a prerelease. Review the files
and notes in GitHub Releases before publishing manually.

Use `Bearing-<version>-macOS-arm64.dmg` in new release notes for Apple silicon.
The updater also accepts the original `Bearing-<version>.dmg` filename.
On Apple silicon, open the DMG and drag Bearing to Applications. The CLI is inside the app bundle. The macOS app is ad hoc signed and unnotarized. Mini Todo desktop and cloud
use `mini-todo-v*`. Mobile uses `mobile-v*`.

## Signing the update manifest

The default empty `update-public-key.hex` enables checksum checks only.
Checksums detect corruption. An Ed25519 signature also authenticates the
manifest against a public key embedded in the desktop build.

To enable signing, generate an Ed25519 key pair on a trusted machine with
OpenSSL 3 or newer. Keep the private PEM outside the repository and store
a backup securely. From `horizons/`, with `KEY` set to a new private file
path outside the checkout, run the following once.

```sh
umask 077
openssl genpkey -algorithm ED25519 -out "$KEY"
openssl pkey -in "$KEY" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > update-public-key.hex
```

Set the repository Actions secret `BEARING_UPDATE_SIGNING_KEY` to the
private PEM. Commit only the 64 lowercase hex characters of the public
key. The draft workflow checks that both keys match and signs the exact
`SHA256SUMS.txt` bytes. Verify that the draft contains `SHA256SUMS.txt.sig`
before publishing. A build with a pinned key rejects missing or invalid
signatures. Keep signing subsequent releases with that key. Old builds
without a pin continue to check only the checksum. This signature is
separate from platform code signing and macOS notarization.
