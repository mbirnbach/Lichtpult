# Packages

Publishing a release on GitHub starts [release.yml](../.github/workflows/release.yml). It runs all
tests on Linux, Windows and macOS, builds the downloads, tries them, and adds them to the release:

| System | Files |
|---|---|
| macOS 11 or later | `.dmg`, one app for Intel and Apple silicon, signed and checked by Apple |
| Windows 10 or later, 64 bit | `-setup.exe`, and `-portable.zip`, which keeps its settings in its own folder |
| Linux, 64 bit | `.deb` for Ubuntu 24.04, Mint 22, Debian 13 and later, `.AppImage`, `.flatpak` |

If anything fails, nothing is added to the release.

## Making a release

1. Set `version` in `Cargo.toml`, run `cargo check`, commit both files and push.
2. On GitHub, create a release with the tag `v` and that version, for example `v0.1.0`.

A pre-release also works without the secrets for signing. Its Mac app is not signed, so macOS blocks it
until someone allows it in System Settings > Privacy & Security.

To try the builds without a release: Actions > Release > Run workflow. The downloads and pictures of
the running app are then at the bottom of the run, for three days.

In a private repository, runs use up the free minutes of the account, and those on macOS and Windows
count several times. That is why it does not run for every push.

## Signing for macOS, once

A release that is not a pre-release needs these secrets in the repository. Only you can create them.

1. **Certificate:** in Keychain Access, under "My Certificates", choose "Developer ID Application",
   export it as `certificate.p12` and give it a new password. It has to include the private key.
2. **Key for Apple's check:** on [App Store Connect](https://appstoreconnect.apple.com/access/integrations/api),
   under Users and Access > Integrations, create a team key with the role "Developer". Download the
   `.p8` file, which is possible only once, and note the key ID and the issuer ID.
3. In the folder of the two files, one after the other. Those without a file ask for the value:

```bash
base64 -i certificate.p12 | gh secret set MACOS_CERTIFICATE --repo mbirnbach/Lichtpult
```

```bash
gh secret set MACOS_CERTIFICATE_PASSWORD --repo mbirnbach/Lichtpult
```

```bash
gh secret set APPLE_API_KEY --repo mbirnbach/Lichtpult < AuthKey_XXXXXXXXXX.p8
```

```bash
gh secret set APPLE_API_KEY_ID --repo mbirnbach/Lichtpult
```

```bash
gh secret set APPLE_API_ISSUER --repo mbirnbach/Lichtpult
```

Then delete `certificate.p12`, and keep the `.p8` file somewhere safe.

## Windows

The installer is not signed, so Windows warns about an unknown publisher ("More info" > "Run
anyway"). That takes a certificate for Windows, which costs money or is free for open source
projects at some providers.

## USB interfaces on Linux

The `.deb` sets up access to USB DMX interfaces. For the AppImage and Flatpak, once:

```bash
sudo cp 70-lichtpult.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=tty --action=change
```

The file is with the downloads.

## On this computer

- macOS: `sh packaging/macos/build.sh` builds `target/Lichtpult.app`
- Linux: `sh packaging/linux/build.sh deb`
- Windows: `packaging\windows\build.ps1`
