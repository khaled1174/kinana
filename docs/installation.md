# Installing Kinana 0.12.0-beta on macOS

The signed package is for Apple Silicon devices. The package requires macOS 27.0 or later and was verified on macOS 27.2.1.

1. From the [0.12.0-beta release page](https://github.com/khaled1174/kinana/releases/tag/v0.12.0-beta), download `Kinana-0.12.0-beta-arm64.dmg`, `SHA256.txt`, and `THIRD_PARTY_NOTICES.md` into one folder.
2. In the download folder, run the following command. It should report OK for the disk image and the notices file.

   ~~~sh
   shasum -a 256 -c SHA256.txt
   ~~~

3. Open the disk image, drag Kinana.app to Applications, then eject the disk image. Open the app from Applications in Finder. The package is signed with Developer ID and notarized by Apple. Gatekeeper may ask you to confirm opening a new download. If it reports that the app is damaged or that the developer cannot be verified, check the checksum and download it again from the release page.
4. Choose a vault path or use the default `~/KinanaVault`, and review the skill discovery results before importing.
5. To install the router, open the router preview in the wizard or settings and confirm both destinations. The router uses the CLI bundled with the app.

## Optional SMB vault

Mount the SMB share in Finder. In Kinana settings, select an empty folder on the share to create a vault. To reconnect, select the folder containing `Kinana.sparsebundle`. Open the vault on only one Mac at a time. Close the app and finish any CLI previews before disconnecting the share. Project copies remain usable offline.

[Privacy](../README.md#privacy) · [Dependency notices](../THIRD_PARTY_NOTICES.md)
