# Code signing policy

**OPPi 1.4.0, 1.3.0, 1.2.0, 1.1.0 and 1.0.0 are unsigned.** Use the [published release checksums](https://github.com/RemindZ/oppi/releases) to compare your download. Anyone can calculate a checksum, so obtain the reference from the official release page. An Authenticode signature also lets Windows check who signed the program.

## Windows releases

We are preparing for SignPath Foundation review. The following credit applies only to releases explicitly marked as signed after approval.

> Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

The two signing targets are OPPi’s Rust terminal and local server. The terminal is named `oppi-shell.exe` on npm and `oppi.exe` in the portable ZIP. The server is `oppi-server.exe` in both. The signature covers each executable. ZIP files, npm archives, JavaScript launchers and third-party software are outside that signature.

## Responsibilities

| Role | Maintainer | Responsibility |
| --- | --- | --- |
| Author | [@RemindZ](https://github.com/RemindZ) | Maintain source and release scripts. |
| Reviewer | [@RemindZ](https://github.com/RemindZ) | Review proposed contributions, including changes to dependencies and build steps. |
| Signing approver | [@RemindZ](https://github.com/RemindZ) | Check the release commit, build origin and files before manually approving each request in SignPath. |

People in these roles must use multi-factor authentication on GitHub and SignPath. Signing is limited to builds of this repository’s reviewed `main` branch on GitHub-hosted runners. The [release procedure](windows-signing.md) requires matching product names and versions, a trusted timestamped signature from SignPath Foundation on both executables and identical executable bytes in the ZIP and Rust npm package.

## Check a download

For a release labeled **signed**, extract the ZIP, open PowerShell in its directory and check both executables before starting them.

```powershell
Get-AuthenticodeSignature -LiteralPath .\oppi.exe, .\oppi-server.exe |
  Select-Object Path, Status, @{Name='Publisher'; Expression={$_.SignerCertificate.Subject}}, TimeStamperCertificate
```

Look for `Valid`, the publisher **SignPath Foundation** and a timestamp certificate on each file. If either check fails, stop and compare with the official [release page](https://github.com/RemindZ/oppi/releases). Report discrepancies with the version and hashes, leaving out personal paths, credentials and project content.

See the [privacy policy](privacy.md) for what OPPi stores locally, when it contacts services and how to remove it.
