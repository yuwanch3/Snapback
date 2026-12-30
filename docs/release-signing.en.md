<p align="right"><strong>English</strong> · <a href="release-signing.md">Bahasa Indonesia</a></p>

# Code signing & Snapback releases

The [`.github/workflows/release.yml`](../.github/workflows/release.yml) workflow signs release artifacts **optionally** based on GitHub repository secrets. No secret is required: when a secret is not configured, the workflow still builds and publishes the artifacts, writes a `::warning::` notice in the job summary, and still produces `SHA256SUMS.txt`.

All secrets are configured in **Settings → Secrets and variables → Actions → New repository secret** on the repo (`yuwanch3/Snapback`). Never store certificates, private keys, or passwords in repository files.

## Why does the Windows warning still appear?

Windows installers from releases without signing secrets are built **without an Authenticode signature**. SmartScreen checks the file's digital signature: when there is no signature, or the signature comes from a certificate that has not yet built up reputation, Windows shows the *"Windows protected your PC"* / *"Unknown publisher"* warning. That warning comes from SmartScreen on the user's computer, not from the build workflow, and cannot be removed merely by changing code or build configuration.

In the `v0.4.0` release, the repo did not yet have the `WINDOWS_CERTIFICATE` secret, so the Windows job wrote `::warning::Windows signing skipped` and the downloaded installer had status `NotSigned` (`Get-AuthenticodeSignature` → `Status: NotSigned`). The same happens on later releases as long as that secret is empty.

What needs to be done to make the warning disappear:

1. Have a Windows **code signing certificate** (EV or OV from a trusted CA, PFX/P12 format along with its password).
2. Store it as the `WINDOWS_CERTIFICATE` (base64 PFX) and `WINDOWS_CERTIFICATE_PASSWORD` secrets in the GitHub repo.
3. Re-run the release workflow (new tag or *Run workflow*), then make sure the **Verify Windows signatures** step passes and `Get-AuthenticodeSignature` on the installer reports `Status: Valid`.

EV certificates are usually trusted by SmartScreen right away; OV certificates and new certificates may still show warnings until publisher reputation builds over time. Until then, users can choose **More info → Run anyway** and verify the release's SHA-256 checksum.

### Behavior per platform without secrets

| Platform | Without signing secrets | What is needed to remove the warning |
|---|---|---|
| Windows | Installer `NotSigned`; SmartScreen may show an *Unknown publisher* warning. | Code signing certificate + `WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD`; time to build reputation. |
| macOS | App is unsigned and not notarized; Gatekeeper may block it or show *"cannot be opened because it is from an unidentified developer"*. | **Developer ID Application** certificate + Apple notarization (Apple ID or API key) + stapling. |
| Linux | `.deb` and `.AppImage` need no OS signature; there is no SmartScreen/Gatekeeper warning. | Verifying `SHA256SUMS.txt` is enough; GPG signatures are optional for release asset authenticity. |

Linux has no centralized code signing mechanism like Windows SmartScreen or macOS Gatekeeper. `.deb` and `.AppImage` packages can be run directly once the checksum matches. When GPG secrets are filled in, every asset also ships with a detached `.asc` signature that can be verified with `gpg --verify`.

## Secrets summary

| Platform | Secret | Required when signing? | Purpose |
|---|---|---|---|
| Windows | `WINDOWS_CERTIFICATE` | yes (trigger) | Base64 contents of the PFX/P12 file (single line, spaces/newlines ignored). |
| Windows | `WINDOWS_CERTIFICATE_PASSWORD` | yes when the certificate is set | Password for the PFX/P12. |
| Windows | `WINDOWS_TIMESTAMP_URL` | no | RFC 3161 timestamp URL; default `http://timestamp.digicert.com`. |
| macOS | `APPLE_CERTIFICATE` | yes (trigger) | **Developer ID Application** certificate (`.p12`) in base64. |
| macOS | `APPLE_CERTIFICATE_PASSWORD` | yes when the certificate is set | Password for the `.p12`. |
| macOS | `APPLE_SIGNING_IDENTITY` | no | codesign identity name; when empty, the workflow uses the first identity found in the temporary keychain. |
| macOS | `KEYCHAIN_PASSWORD` | no | Temporary keychain password; when empty, one is generated randomly per run. |
| macOS | `APPLE_ID` + `APPLE_PASSWORD` + `APPLE_TEAM_ID` | one of the notarization methods | Notarization via Apple ID (password = *app-specific password*). All three must be filled in. |
| macOS | `APPLE_API_KEY` + `APPLE_API_ISSUER` + `APPLE_API_KEY_P8` | one of the notarization methods | Notarization via App Store Connect API key. `APPLE_API_KEY` = Key ID, `APPLE_API_ISSUER` = Issuer ID, `APPLE_API_KEY_P8` = contents of the `.p8` file. All three must be filled in. |
| All | `GPG_PRIVATE_KEY` | yes (GPG trigger) | ASCII-armored GPG private key for detached signatures of all assets. |
| All | `GPG_PASSPHRASE` | no | Private key passphrase; leave empty if the key has no passphrase. |
| All | `GPG_KEY_ID` | no | Key ID/fingerprint to select the key when the keyring holds more than one key. |

## Windows (Authenticode + timestamp)

The workflow (`windows-x64` and `windows-arm64` jobs) runs the **Prepare Windows code signing** step:

1. Decode `WINDOWS_CERTIFICATE` (base64) into a temporary `.pfx` file in the runner's temp folder.
2. Import the PFX into the `Cert:\CurrentUser\My` certificate store using the password.
3. Write a temporary Tauri config (`TAURI_BUILD_CONFIG`) containing:

   ```json
   {
     "bundle": {
       "windows": {
         "certificateThumbprint": "<thumbprint>",
         "digestAlgorithm": "sha256",
         "timestampUrl": "http://timestamp.digicert.com"
       }
     }
   }
   ```

4. `npx tauri build` signs the app binary and the NSIS installer using that config.
5. The **Verify Windows signatures** step checks `snapback-desktop.exe` and every NSIS installer `*.exe` with `Get-AuthenticodeSignature`; any status other than `Valid` fails the job.

Preparing the secret in Windows PowerShell:

```powershell
$bytes = [System.IO.File]::ReadAllBytes("C:\path\certificate.pfx")
$base64 = [Convert]::ToBase64String($bytes)
$base64 | Set-Clipboard   # paste into the WINDOWS_CERTIFICATE secret
```

`WINDOWS_CERTIFICATE_PASSWORD` holds the PFX password. The certificate must be a Windows-valid *code signing certificate* (e.g. an EV/OV code signing certificate from a trusted CA) so that SmartScreen stops flagging the installer as unknown once reputation builds up.

When `WINDOWS_CERTIFICATE` is empty, the preparation step only writes a warning and the Windows artifacts are built **without a signature**; signature verification is skipped as well.

## macOS (codesign + notarization + stapling)

The workflow (`macos-arm64` and `macos-x64` jobs) runs the **Prepare macOS code signing and notarization** step:

1. Decode `APPLE_CERTIFICATE` into a `.p12` in the runner's temp folder.
2. Create a temporary keychain (password from `KEYCHAIN_PASSWORD` or random), import the certificate, then make it the default keychain for the build process.
3. Determine `APPLE_SIGNING_IDENTITY` from the secret or from the first codesigning identity found in the keychain.
4. Write `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, and `APPLE_SIGNING_IDENTITY` to `GITHUB_ENV` so Tauri signs the `.app` and `.dmg`.
5. When one of the notarization credential sets is complete, the workflow exports the notarization environment Tauri reads:
   - Apple ID: `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`.
   - API key: `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH` (temporary `.p8` file from `APPLE_API_KEY_P8`).

Preparing the secrets:

```bash
# macOS/Linux: base64 without line breaks
base64 < DeveloperIDApplication.p12 | tr -d '\n' > cert.b64
# copy the contents of cert.b64 into the APPLE_CERTIFICATE secret
# copy the contents of AuthKey_<KEYID>.p8 into the APPLE_API_KEY_P8 secret
```

The **Verify macOS signatures and notarization** step always runs `codesign --verify --deep --strict` on the `.app` when signing is active. When the notarization credentials are complete, that step also runs `xcrun stapler validate` and `spctl --assess` on the `.dmg`/`.app`; when they are incomplete, notarization is skipped with a warning (the app stays signed but is not notarized).

When `APPLE_CERTIFICATE` is empty, macOS artifacts are built **without a signature** and Gatekeeper may show a warning the first time the app is opened. When only the certificate is filled in without complete notarization credentials, the app is signed but not notarized.

## Linux and release GPG signatures

Linux desktop packages (`.deb`, `.AppImage`) are built in the `linux-x64` job. Snapback has no native Linux package certificate; the integrity of all release assets (Windows, macOS, Linux, CLI, and `SHA256SUMS.txt`) is protected by SHA-256 checksums and, when `GPG_PRIVATE_KEY` is filled in, **ASCII-armored detached GPG signatures** (`.asc`).

The **Generate SHA-256 checksums and GPG signatures** step in the `release` job:

1. Flattens all artifacts into the `upload/` folder.
2. Writes `SHA256SUMS.txt` (`sha256sum * > SHA256SUMS.txt`).
3. When `GPG_PRIVATE_KEY` is empty: stops with a warning; the release still contains checksums without `.asc`.
4. When filled in: imports the key into a temporary `GNUPGHOME`, signs every asset file as `<name>.asc`, signs `SHA256SUMS.txt` as `SHA256SUMS.txt.asc`, then exports the public key to `SNAPBACK_GPG_PUBLIC_KEY.asc`.

Preparing the secret:

```bash
gpg --armor --export-secret-keys <KEY_ID> > private.asc   # paste into the GPG_PRIVATE_KEY secret
# GPG_KEY_ID is optional (fingerprint/key id); GPG_PASSPHRASE is optional
```

## Verifying a release

After downloading the assets from the Releases page:

```bash
# Checksums (Linux/macOS; on Windows use Get-FileHash or certutil)
sha256sum -c SHA256SUMS.txt

# Checksum and asset signatures (when .asc files are available)
gpg --import SNAPBACK_GPG_PUBLIC_KEY.asc
gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt
gpg --verify Snapback_0.6.3_x64-setup.exe.asc Snapback_0.6.3_x64-setup.exe
```

Windows PowerShell:

```powershell
Get-AuthenticodeSignature .\Snapback_0.6.3_x64-setup.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
Get-FileHash .\Snapback_0.6.3_x64-setup.exe -Algorithm SHA256
```

macOS:

```bash
codesign --verify --deep --strict --verbose=2 /Applications/Snapback.app
spctl --assess --type execute --verbose=2 /Applications/Snapback.app
xcrun stapler validate Snapback_0.6.3_aarch64.dmg
```

## Behavior when secrets are incomplete

| Condition | Result |
|---|---|
| All secrets empty | All artifacts are built and published unsigned; `SHA256SUMS.txt` is still present; the workflow succeeds with warnings. |
| `WINDOWS_CERTIFICATE` is set but the password is empty | The Windows job fails with a clear message. |
| `APPLE_CERTIFICATE` is set but the password is empty | The macOS job fails with a clear message. |
| `APPLE_CERTIFICATE` is set without complete notarization credentials | The macOS app is signed, not notarized; notarization/stapling verification is skipped. |
| `GPG_PRIVATE_KEY` is set but no usable secret key exists | The release job fails with a clear message. |

Thus a repo without secrets can still release testable builds, while a repo that fills in the secrets produces signed artifacts and (for macOS) notarized ones without changing the workflow.
