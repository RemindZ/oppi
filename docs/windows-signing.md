# Windows release signing

This is the maintainer procedure for the [code signing policy](code-signing.md). The regular local build remains available without an account. A signed release requires acceptance into the [SignPath Foundation program](https://signpath.org/apply).

## One-time setup

1. Enable MFA on GitHub and SignPath. Review the [Foundation terms](https://signpath.org/terms) and keep the policy and [privacy notice](privacy.md) linked from the project and download pages.
2. In SignPath, configure the [GitHub trusted build system](https://docs.signpath.io/trusted-build-systems/github) for `RemindZ/oppi`. Restrict release signing to this repository, its reviewed workflow and `refs/heads/main`. Use GitHub-hosted runners and manual approval. Give the submitter no approval rights. Limit the SignPath GitHub App to this repository if requested.
3. Import [the artifact configuration](../scripts/signpath-artifact.xml) as the project default. It accepts a ZIP with an exact shell and server filename. Check the version parameter against the release commit. Keep the production signing policy separate from test signing.
4. Create a GitHub environment named `signpath-production` restricted to `main`. Store the submitter token in its `SIGNPATH_API_TOKEN` secret. Set environment variables in GitHub’s **Variables** section for `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG`. Use the values assigned to the project. Never put tokens in a workflow input, repository file or chat.

## Release

1. Review the commit, package versions, dated changelog entry and dependency locks on `main`. Check the Windows SDK includes the x64 resource compiler. Run `pnpm package:windows` locally for an unsigned rehearsal. This does not request signing.
2. On GitHub, open **Actions → [Sign Windows release](https://github.com/RemindZ/oppi/actions/workflows/windows-signing.yml) → Run workflow** on `main` and select **Request approval to sign the Windows release on main**. Normal pushes and pull requests cannot request signatures.
3. Wait for validation. A fresh Windows runner builds the two executables with Cargo’s locked dependency graph and checks their product, filename and version resources. The following job sends the GitHub artifact ID to SignPath. Its submitter token is limited to that step.
4. In SignPath, confirm the origin, commit, version, workflow and two files before approving. The job waits up to one hour. Rejection, timeout or a missing signature stops the release. Never substitute the unsigned input.
5. Download `oppi-windows-release` from the successful run. Check the sums and both signatures. The packager compares the returned signed executables byte for byte with both distribution archives. It does not publish to GitHub Releases or npm.
6. Publish only the verified files from that run. Include the [Code signing policy](https://github.com/RemindZ/oppi/blob/main/docs/code-signing.md) link on the download page and identify the signed executables. Rebuilding locally changes the bytes.
