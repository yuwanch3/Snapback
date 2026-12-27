<p align="right"><a href="release-signing.en.md">English</a> · <strong>Bahasa Indonesia</strong></p>

# Code signing & rilis Snapback

Workflow [`.github/workflows/release.yml`](../.github/workflows/release.yml) menandatangani artefak rilis **secara opsional** berdasarkan secret repositori GitHub. Tidak ada secret yang wajib diisi: bila secret tidak dikonfigurasi, workflow tetap membangun dan menerbitkan artefak, menulis peringatan `::warning::` di ringkasan job, dan tetap menghasilkan `SHA256SUMS.txt`.

Semua secret diatur di **Settings → Secrets and variables → Actions → New repository secret** pada repo (`yuwanch3/Snapback`). Jangan pernah menyimpan sertifikat, private key, atau password di file repo.

## Mengapa peringatan Windows masih muncul?

Installer Windows dari rilis tanpa secret signing dibuat **tanpa Authenticode signature**. SmartScreen memeriksa tanda tangan digital file: bila tidak ada tanda tangan, atau tanda tangan berasal dari sertifikat yang belum memiliki reputasi, Windows menampilkan peringatan *"Windows protected your PC"* / *"Unknown publisher"*. Peringatan itu muncul dari SmartScreen di komputer pengguna, bukan dari workflow build, dan tidak bisa dihilangkan hanya dengan mengubah kode atau konfigurasi build.

Pada rilis `v0.4.0`, repo belum memiliki secret `WINDOWS_CERTIFICATE`, sehingga job Windows menulis `::warning::Windows signing skipped` dan installer yang diunduh berstatus `NotSigned` (`Get-AuthenticodeSignature` → `Status: NotSigned`). Hal yang sama terjadi pada rilis berikutnya selama secret tersebut kosong.

Yang perlu dilakukan agar peringatan hilang:

1. Miliki **code signing certificate** untuk Windows (EV atau OV dari CA tepercaya, format PFX/P12 beserta password-nya).
2. Simpan sebagai secret `WINDOWS_CERTIFICATE` (base64 PFX) dan `WINDOWS_CERTIFICATE_PASSWORD` di repo GitHub.
3. Jalankan ulang workflow rilis (tag baru atau *Run workflow*), lalu pastikan langkah **Verify Windows signatures** lulus dan `Get-AuthenticodeSignature` pada installer menunjukkan `Status: Valid`.

Sertifikat EV biasanya langsung dipercaya SmartScreen; sertifikat OV dan sertifikat baru dapat tetap memunculkan peringatan sampai reputasi publisher terbentuk dari waktu ke waktu. Sampai itu terjadi, pengguna dapat memilih **More info → Run anyway** dan memverifikasi checksum SHA-256 rilis.

### Perilaku per platform tanpa secret

| Platform | Tanpa secret signing | Yang diperlukan untuk menghilangkan peringatan |
|---|---|---|
| Windows | Installer `NotSigned`; SmartScreen dapat menampilkan peringatan *Unknown publisher*. | Sertifikat code signing + `WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD`; waktu membangun reputasi. |
| macOS | Aplikasi tidak ditandatangani dan tidak di-notarize; Gatekeeper dapat memblokir atau menampilkan *"cannot be opened because it is from an unidentified developer"*. | Sertifikat **Developer ID Application** + notarization Apple (Apple ID atau API key) + stapling. |
| Linux | `.deb` dan `.AppImage` tidak membutuhkan tanda tangan OS; tidak ada peringatan SmartScreen/Gatekeeper. | Cukup verifikasi `SHA256SUMS.txt`; tanda tangan GPG opsional untuk keaslian aset rilis. |

Linux tidak memiliki mekanisme code signing terpusat seperti Windows SmartScreen atau macOS Gatekeeper. Paket `.deb` dan `.AppImage` dapat langsung dijalankan setelah checksum cocok. Bila secret GPG diisi, setiap aset juga disertai tanda tangan detached `.asc` yang dapat diverifikasi dengan `gpg --verify`.

## Ringkasan secret

| Platform | Secret | Wajib bila menandatangani? | Fungsi |
|---|---|---|---|
| Windows | `WINDOWS_CERTIFICATE` | ya (pemicu) | Isi file PFX/P12 dalam base64 (satu baris, spasi/baris baru diabaikan). |
| Windows | `WINDOWS_CERTIFICATE_PASSWORD` | ya bila sertifikat diisi | Password untuk PFX/P12. |
| Windows | `WINDOWS_TIMESTAMP_URL` | tidak | URL timestamp RFC 3161; default `http://timestamp.digicert.com`. |
| macOS | `APPLE_CERTIFICATE` | ya (pemicu) | Sertifikat **Developer ID Application** (`.p12`) dalam base64. |
| macOS | `APPLE_CERTIFICATE_PASSWORD` | ya bila sertifikat diisi | Password untuk `.p12`. |
| macOS | `APPLE_SIGNING_IDENTITY` | tidak | Nama identity codesign; bila kosong, workflow memakai identity pertama yang ditemukan di keychain sementara. |
| macOS | `KEYCHAIN_PASSWORD` | tidak | Password keychain sementara; bila kosong dibuat acak per run. |
| macOS | `APPLE_ID` + `APPLE_PASSWORD` + `APPLE_TEAM_ID` | salah satu cara notarization | Notarization lewat Apple ID (password = *app-specific password*). Harus diisi ketiganya. |
| macOS | `APPLE_API_KEY` + `APPLE_API_ISSUER` + `APPLE_API_KEY_P8` | salah satu cara notarization | Notarization lewat App Store Connect API key. `APPLE_API_KEY` = Key ID, `APPLE_API_ISSUER` = Issuer ID, `APPLE_API_KEY_P8` = isi file `.p8`. Harus diisi ketiganya. |
| Semua | `GPG_PRIVATE_KEY` | ya (pemicu GPG) | Private key GPG ASCII-armored untuk tanda tangan detached semua aset. |
| Semua | `GPG_PASSPHRASE` | tidak | Passphrase private key; kosongkan bila key tanpa passphrase. |
| Semua | `GPG_KEY_ID` | tidak | Key ID/fingerprint untuk memilih key bila keyring berisi lebih dari satu key. |

## Windows (Authenticode + timestamp)

Workflow (job `windows-x64` dan `windows-arm64`) menjalankan langkah **Prepare Windows code signing**:

1. Decode `WINDOWS_CERTIFICATE` (base64) menjadi file `.pfx` sementara di folder temp runner.
2. Mengimpor PFX ke penyimpanan sertifikat `Cert:\CurrentUser\My` memakai password.
3. Menulis konfigurasi Tauri sementara (`TAURI_BUILD_CONFIG`) berisi:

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

4. `npx tauri build` menandatangani binary aplikasi dan installer NSIS memakai konfigurasi tersebut.
5. Langkah **Verify Windows signatures** memeriksa `snapback-desktop.exe` dan semua `*.exe` installer NSIS dengan `Get-AuthenticodeSignature`; status selain `Valid` menggagalkan job.

Menyiapkan secret di Windows PowerShell:

```powershell
$bytes = [System.IO.File]::ReadAllBytes("C:\path\sertifikat.pfx")
$base64 = [Convert]::ToBase64String($bytes)
$base64 | Set-Clipboard   # tempel ke secret WINDOWS_CERTIFICATE
```

`WINDOWS_CERTIFICATE_PASSWORD` diisi password PFX. Sertifikat harus berupa *code signing certificate* yang valid untuk Windows (mis. EV/OV code signing dari CA tepercaya) agar SmartScreen tidak lagi menandai installer sebagai tidak dikenal setelah reputasi terbentuk.

Bila `WINDOWS_CERTIFICATE` kosong, langkah persiapan hanya menulis peringatan dan artefak Windows dibangun **tanpa tanda tangan**; verifikasi tanda tangan juga dilewati.

## macOS (codesign + notarization + stapling)

Workflow (job `macos-arm64` dan `macos-x64`) menjalankan langkah **Prepare macOS code signing and notarization**:

1. Decode `APPLE_CERTIFICATE` menjadi `.p12` di folder temp runner.
2. Membuat keychain sementara (password dari `KEYCHAIN_PASSWORD` atau acak), mengimpor sertifikat, lalu menjadikannya default keychain untuk proses build.
3. Menentukan `APPLE_SIGNING_IDENTITY` dari secret atau dari identity codesigning pertama yang ditemukan di keychain.
4. Menulis `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, dan `APPLE_SIGNING_IDENTITY` ke `GITHUB_ENV` sehingga Tauri menandatangani `.app` dan `.dmg`.
5. Bila salah satu set kredensial notarization lengkap, workflow mengekspor environment notarization yang dibaca Tauri:
   - Apple ID: `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`.
   - API key: `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH` (file `.p8` sementara dari `APPLE_API_KEY_P8`).

Menyiapkan secret:

```bash
# macOS/Linux: base64 tanpa line break
base64 < DeveloperIDApplication.p12 | tr -d '\n' > cert.b64
# salin isi cert.b64 ke secret APPLE_CERTIFICATE
# salin isi AuthKey_<KEYID>.p8 ke secret APPLE_API_KEY_P8
```

Langkah **Verify macOS signatures and notarization** selalu menjalankan `codesign --verify --deep --strict` pada `.app` bila signing aktif. Bila kredensial notarization lengkap, langkah itu juga menjalankan `xcrun stapler validate` dan `spctl --assess` untuk `.dmg`/`.app`; bila tidak lengkap, notarization dilewati dengan peringatan (aplikasi tetap tertanda tangan tetapi belum di-notarize).

Bila `APPLE_CERTIFICATE` kosong, artefak macOS dibangun **tanpa tanda tangan** dan Gatekeeper dapat menampilkan peringatan saat aplikasi pertama kali dibuka. Bila hanya sertifikat yang diisi tanpa kredensial notarization lengkap, aplikasi ditandatangani tetapi tidak di-notarize.

## Linux dan tanda tangan GPG rilis

Paket desktop Linux (`.deb`, `.AppImage`) dibangun di job `linux-x64`. Snapback tidak memiliki sertifikat paket Linux native; integritas seluruh aset rilis (Windows, macOS, Linux, CLI, dan `SHA256SUMS.txt`) dilindungi dengan checksum SHA-256 dan, bila `GPG_PRIVATE_KEY` diisi, tanda tangan **GPG detached ASCII-armored** (`.asc`).

Langkah **Generate SHA-256 checksums and GPG signatures** di job `release`:

1. Meratakan semua artefak ke folder `upload/`.
2. Menulis `SHA256SUMS.txt` (`sha256sum * > SHA256SUMS.txt`).
3. Bila `GPG_PRIVATE_KEY` kosong: berhenti dengan peringatan; rilis tetap berisi checksum tanpa `.asc`.
4. Bila diisi: mengimpor key ke `GNUPGHOME` sementara, menandatangani setiap file aset menjadi `<nama>.asc`, menandatangani `SHA256SUMS.txt` menjadi `SHA256SUMS.txt.asc`, lalu mengekspor public key ke `SNAPBACK_GPG_PUBLIC_KEY.asc`.

Menyiapkan secret:

```bash
gpg --armor --export-secret-keys <KEY_ID> > private.asc   # isi ke secret GPG_PRIVATE_KEY
# GPG_KEY_ID opsional (fingerprint/key id); GPG_PASSPHRASE opsional
```

## Memverifikasi rilis

Setelah aset diunduh dari halaman Releases:

```bash
# Checksum (Linux/macOS; di Windows gunakan Get-FileHash atau certutil)
sha256sum -c SHA256SUMS.txt

# Tanda tangan checksum dan aset (bila .asc tersedia)
gpg --import SNAPBACK_GPG_PUBLIC_KEY.asc
gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt
gpg --verify Snapback_0.5.0_x64-setup.exe.asc Snapback_0.5.0_x64-setup.exe
```

Windows PowerShell:

```powershell
Get-AuthenticodeSignature .\Snapback_0.5.0_x64-setup.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
Get-FileHash .\Snapback_0.5.0_x64-setup.exe -Algorithm SHA256
```

macOS:

```bash
codesign --verify --deep --strict --verbose=2 /Applications/Snapback.app
spctl --assess --type execute --verbose=2 /Applications/Snapback.app
xcrun stapler validate Snapback_0.5.0_aarch64.dmg
```

## Perilaku saat secret tidak lengkap

| Kondisi | Hasil |
|---|---|
| Semua secret kosong | Semua artefak dibangun dan diterbitkan tanpa tanda tangan; `SHA256SUMS.txt` tetap ada; workflow sukses dengan peringatan. |
| `WINDOWS_CERTIFICATE` diisi tetapi password kosong | Job Windows gagal dengan pesan jelas. |
| `APPLE_CERTIFICATE` diisi tetapi password kosong | Job macOS gagal dengan pesan jelas. |
| `APPLE_CERTIFICATE` diisi tanpa kredensial notarization lengkap | Aplikasi macOS ditandatangani, tidak di-notarize; verifikasi notarization/stapling dilewati. |
| `GPG_PRIVATE_KEY` diisi tetapi tidak ada secret key yang bisa dipakai | Job release gagal dengan pesan jelas. |

Dengan demikian repo tanpa secret tetap dapat merilis build yang dapat diuji, sedangkan repo yang mengisi secret menghasilkan artefak tertanda tangan dan (untuk macOS) ter-notarize tanpa mengubah workflow.
