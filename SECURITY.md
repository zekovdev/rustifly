# Security

## Supported versions

Only the [latest release](https://github.com/zekovdev/rustifly/releases/latest)
gets security fixes. Update before you report a problem, if you can.

## Report a vulnerability

Please don't describe a vulnerability in a public issue.

1. Open the [Security tab](https://github.com/zekovdev/rustifly/security) and
   choose **Report a vulnerability**. Only zekovdev can read the report.
2. If the button isn't there, open an
   [issue](https://github.com/zekovdev/rustifly/issues/new/choose) that only
   asks for a private contact. Leave out every detail of the problem.

Include the version, the steps to reproduce it and what an attacker could do.
Remove tokens, Client IDs, account names and personal paths from logs.

Rustifly is maintained by one person in their spare time, so there is no
guaranteed response time.

## What matters most

- The sign-in and how it is stored: [How Rustifly connects](docs/_reference/how-it-connects.md)
- The updater, which accepts only files that match checksums signed with the
  [Rustifly public key](assets/update-public-key.hex)
- What Rustifly stores and sends: [Privacy](docs/_reference/privacy.md)

Problems in Spotify's own services or in Soloist belong to
[Spotify](https://www.spotify.com/safetyandprivacy).

## Check a download

Each release includes `checksums.txt`. In PowerShell, compare its value with:

```powershell
Get-FileHash .\rustifly-v3.2.0-x86_64-pc-windows-msvc.msi -Algorithm SHA256
```

The certificate on the installer and the app is self-signed, so Windows can
show a warning even when the hash is right.
