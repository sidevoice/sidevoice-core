# Releasing

This file is self-sufficient: it holds what anyone needs to build, release and download this repository. The maintainers also follow an internal release guideline shared by all Sidevoice repositories ([releasing guideline](https://github.com/sidevoice/.github-private/blob/main/docs/releasing.md), maintainers only; nothing here depends on it).

One version for the core, tagged `vX.Y.Z`. It lives in `Cargo.toml` (and the root package entry of `Cargo.lock`);
release-please moves it (`release-please-config.json`). Never edit it by hand. The core is distributed as GitHub
Releases of this repository.

The workspace's other member, `platform/` (`sidevoice-platform`, the OS code the connector shares), is released with
the core: release-please moves its version to the same one, in its `Cargo.toml` and `Cargo.lock`, and the same
`vX.Y.Z` tag marks it. It has no tag, release or assets of its own. Consumers outside this repository depend on it
by git at a release tag, never `nightly` or a branch:
`sidevoice-platform = { git = "https://github.com/sidevoice/sidevoice-core", tag = "vX.Y.Z" }`.

`xtask/` is a workspace of its own and its `Cargo.lock` records `sidevoice-platform`'s version, which release-please's
`extra-files` cannot edit in a lockfile. So the `release-please` workflow copies the version from the root `Cargo.lock`
into `xtask/Cargo.lock` on the release PR's branch (a commit made through the GitHub API, so it is signed), then dispatches the checks.

## What each act means

| Act | Who | What happens |
|---|---|---|
| Open / update a PR | anyone | `ci`: format and Clippy, then on every target the tests and the release packaging (`cargo xtask dist build`, then `dist package`), publishing nothing. **PR title is a conventional commit**. |
| Squash-merge into `main` | reviewer | The PR title becomes the commit. `release` runs: per target it runs the tests, builds and packages the native core; then it attests the assets, attaches them to the `nightly` pre-release, reads them back, verifies them and publishes. release-please opens or updates the **release PR** ("chore(main): release X.Y.Z"). |
| Merge the release PR | a maintainer | **This is the release.** release-please tags `vX.Y.Z` and creates a draft GitHub Release whose notes are that version's changelog; `release` runs from the tag, attaches and verifies the assets, and publishes the Release. |

The tests are part of the build: an asset is only produced on a target where the whole suite passed. Everything
besides the GitHub steps is code in `xtask/` (`cargo xtask dist [build | package] | verify | verify-floor | manifest | publish`): run `cargo xtask dist` on a machine to get that machine's archive, built, packaged and verified exactly as
the release one. A pull request already runs that packaging on every target. On Windows `dist` needs `zstd` on the `PATH` (CI installs it). On Linux `dist` needs
[zig](https://ziglang.org), [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) and `readelf` on
the `PATH` (CI installs the zig and cargo-zigbuild pinned in `.github/actions/setup`), and `cargo xtask verify-floor
<archive>` (needs Docker) starts the archive's core again in a container of the oldest distribution it supports; CI
runs it after `dist` on both Linux targets. See [Linux: the glibc floor](#linux-the-glibc-floor).

## Linux: the glibc floor

A Linux binary only starts where the system's C library is at least as new as the newest glibc symbol it, or a
library it loads, was linked against. Built plainly on the `ubuntu-24.04` runners, the core needed glibc 2.39 and
did not start on Debian 12 or Ubuntu 22.04. The floor is fixed in `xtask/src/glibc.rs` (`FLOOR`, today **glibc
2.28**: Debian 10, Ubuntu 20.04, RHEL/AlmaLinux 8, Amazon Linux 2023 and every later release) and enforced:

- `dist` links the Linux binary with `cargo zigbuild --target <arch>-unknown-linux-gnu.2.28` (zig's glibc 2.28 stubs
  instead of the runner's library) and records the floor in the archive's inventory (`"glibc": "2.28"`). Everything
  it links (Rust, BoringSSL) is compiled against the floor; the C++ in BoringSSL takes zig's libc++, linked
  statically. The binary loads no library beyond the system's.
- `verify` reads the GLIBC symbol versions of the binary (`readelf --version-info`) and fails if any is newer than the
  floor the inventory records, or if it loads a library that is not on every glibc system; its report gives the
  floor and the newest version really needed.
- `verify-floor` starts the core in `almalinux:8` (pinned by digest in `glibc.rs`, glibc exactly 2.28), after
  checking the container's glibc: the unpacked tree mounted read-only, no network, driven by the xtask itself built
  against the floor (`verify-tree`).

Raising or lowering the floor is a change of `FLOOR` and `FLOOR_IMAGE` together. Musl-based systems (Alpine) are not
supported.

## Windows code signing

`release.yml` signs `sidevoice-core.exe` with Azure Artifact Signing (account `Sidevoice`, Public Trust profile
`sidevoice-public-trust`, signer Twentynine Tech; RFC 3161 timestamp, SHA-256), between `cargo xtask dist build` and
`cargo xtask dist package`. `package` never builds: it copies the binary as it is, so the archive's inventory, its digest,
the manifest, `SHA256SUMS` and the attestation are all over the signed binary (the PDB Sentry gets is unaffected). The job
then unpacks the final archive and fails unless every `.exe` and `.dll` in it passes `signtool verify /pa`, is
timestamped and names Twentynine Tech as signer.

It logs in with `azure/login` over OIDC, no secret, as the user-assigned identity `sidevoice-release-signing`
(sidevoice/infrastructure, `module.signing`), whose federated credential trusts this repository's `refs/heads/main` only.
So it signs exactly when `github.ref` is `refs/heads/main`: the nightly, release-please's call (a called workflow runs
with its caller's ref; `release-please.yml` grants `id-token: write`) and a dispatch from main, by the same steps
whatever `tag` is built, so every nightly proves the release path. A dispatch from any other ref builds unsigned and
never logs in. A pull request runs `dist build` and `dist package` with nothing between them.

The ref a run executes from is not enough on its own, since a dispatch names the `tag` to build. Before any of this
repository's code runs, the workflow's first job (`ref`, inline shell over the GitHub API, no checkout) resolves the
commit every other job checks out: on a push, the commit pushed to main; with a `tag`, the commit of a `vX.Y.Z` tag
that main already contains. Any other tag, branch or commit fails the run, and the jobs check out the resolved SHA,
never the tag's name. So a signed binary is always built from a commit on `main`; anyone who can push to `main`, merge
there or create a `vX.Y.Z` tag on one of its commits can still get it signed.

## Crash reports

The core sends its own crash reports to Sentry (README, "Security"; `rust/crash.rs`). Only the release and nightly builds can:
`release.yml` gives `cargo xtask dist build` the organisation's variable `SENTRY_DSN` as `SIDEVOICE_SENTRY_DSN`, which the build
bakes in (`option_env!`); a pull request, a local build and `cargo test` have none, and a build without a DSN sends
nothing. `vars` need no passing to a called workflow, but a secret does: `release-please.yml` hands `SENTRY_AUTH_TOKEN` to
`release.yml` by name (declared under `workflow_call.secrets`, never `secrets: inherit`). The token needs only
`project:releases` and `project:write`.

The release profile keeps line tables and does not strip (`debug = "line-tables-only"`, `strip = "none"`, as on MSVC a
build that strips has no PDB), and `.cargo/config.toml` links Linux with `--build-id=sha1`. `cargo xtask dist` then splits the debug
files off (`xtask/src/debug_files.rs`) and leaves them in `native/debug`, never in the archive: the unstripped Linux binary
(checked: line tables and a build id), a `.dSYM` on macOS, the PDB on Windows. The binary it ships has no debug sections and
keeps its symbol table, so frames have function names whatever Sentry does. After each target's package, the workflow
installs `sentry-cli` on its own (`npm install --global --ignore-scripts`, no secret in that step) and runs
`cargo xtask sentry-upload` with `secrets.SENTRY_AUTH_TOKEN` in that step's environment alone: it creates the release
`sidevoice-core@<version>` in the organisation `twentynine-tech-sl`, project `sidevoice`, uploads `native/debug` and
finalises it. The workflow checks out without persisting credentials.

## Assets

- `sidevoice-core-<version>-<target>.tar.zst` for `macos-aarch64`, `linux-x86_64`, `linux-aarch64` and `windows-x86_64` (on the nightly,
  `sidevoice-core-nightly-<target>.tar.zst`, fixed names whose download URLs never change): the relocatable native
  core per target (`bin/sidevoice-core`, `bin/sidevoice-core.exe` on Windows, and its licence notices; archive kind `rust-native-v2`). The
  source commit is in the manifest and in each archive's `native-core.json`, and on Linux the glibc floor too. The
  Linux archives run on glibc 2.28 or newer, x86_64 and arm64; the macOS one on Apple silicon.
  The Windows one is built natively with MSVC and the C runtime linked statically (`.cargo/config.toml`), so it needs
  no Visual C++ Redistributable: `dist` and `verify` fail a binary that imports any DLL outside a fixed baseline of
  Windows system libraries (`xtask/src/libraries.rs`). Its inventory names `bin/sidevoice-core.exe` as the
  `entrypoint`. Its `sidevoice-core.exe` is Authenticode-signed on nightlies and releases (see
  [Windows code signing](#windows-code-signing)), and there is no installer: the archive is the whole Windows
  distribution, which the connector bundles. Nothing else is published per target (no wheel or package), so Windows
  needs nothing more here.
  A failure on any target (Windows included) blocks the whole release: the connector pins one core version and needs every
  target's archive, so nothing is published partially.
- `native-core-manifest.json`: every archive with its digest and size, bound to the source commit.
- `SHA256SUMS`.
- `attestation.sigstore.json`: one SLSA provenance attestation whose subjects are every archive and the manifest.

The signer is the workflow `release.yml` on `main`, for nightlies and releases alike. Verify an asset with:

```sh
gh attestation verify sidevoice-core-0.2.0-linux-x86_64.tar.zst \
  --repo sidevoice/sidevoice-core \
  --bundle attestation.sigstore.json \
  --cert-identity 'https://github.com/sidevoice/sidevoice-core/.github/workflows/release.yml@refs/heads/main' \
  --deny-self-hosted-runners
```

The changelog is written from the squashed PR titles. To change it, edit `CHANGELOG.md` in the release PR right
before merging it: any later merge into `main` regenerates the PR. After the release, fix the notes on the
Release itself.

## Which version comes next

`fix:` → patch, `feat:` → minor. While the version is 0.x a breaking change (`feat!:` or a `BREAKING CHANGE:`
footer) bumps the minor, not the major. `docs:`, `chore:`, `ci:`, `test:`, `refactor:` alone make no release.

## A release candidate, or any explicit version

Put the footer as the **last line of a PR's description** (the squash commit takes the description as its body):

```
Release-As: 0.3.0-rc.1
```

The release PR then proposes exactly that version. A version with a `-` suffix is published as a **pre-release and
never as latest**. The next candidate is `Release-As: 0.3.0-rc.2`; the final one is `Release-As: 0.3.0` (say it:
after a candidate, do not leave the next version to the computation). With nothing else to merge, a PR with one
empty commit (`git commit --allow-empty`) carries the footer.

## Nightly

Every green `release` run on `main` moves the tag `nightly` to that commit and replaces every asset of the one `nightly`
pre-release. Its notes give the commit and its date. It is a snapshot, not a version: never latest, and
release-please ignores the tag. Pin a `vX.Y.Z` release, never `nightly`.

Build artifacts on Actions runs are kept 7 days, for debugging only. Download from Releases.

## When something fails

- A release build or its verification fails: the Release stays a draft, its tag in place. Fix forward if needed,
  then re-run the failed jobs of that `release-please` run. Nothing is published until every check passed.
- The tagged commit itself cannot build (re-running fails the same way): as long as the Release was never
  published, delete the draft and its tag, fix on `main`, tag the fixed commit with the same `vX.Y.Z`, create the
  draft Release again and run `release.yml` by hand with that tag (`gh workflow run release.yml -f tag=vX.Y.Z`).
- A `nightly` run fails: the previous snapshot stays. The next green push replaces it.
- A release run is never cancelled half-way; nightlies queue behind each other.

## Compatibility with the released clients

`compat` runs every Monday (and by hand): `cargo xtask compat` takes the latest published `vX.Y.Z` release of
sidevoice-connector and of sidevoice-web (never `nightly`), checks its assets against its `SHA256SUMS`, and runs
`tests/compat.rs` against them with this core built from `main`: the released connector (`sidevoice-uplink-*.tgz`,
run with Node) links to the core, takes a typed input and publishes a reply; every node route the released web
bundle (`sidevoice-web-*.tar.gz`) names exists. A failure opens an issue labelled `compat`, or comments on the open
one. A repository with no published release is skipped and said so in the log: today neither has one, so the
check waits for each one's first release. `SIDEVOICE_COMPAT_CONNECTOR_TAG` / `SIDEVOICE_COMPAT_WEB_TAG` check another
tag instead (a candidate, or `nightly`).

## What this needs from the repository settings

Set by the maintainers in the repository; nothing for anyone else to do.

- Settings → Actions → General → **Allow GitHub Actions to create and approve pull requests**: without it
  release-please cannot open its PR.
- Squash merging, with the PR title as the commit message.
- `ci` and **PR title is a conventional commit** run on every PR; release-please's own PR gets both through a
  dispatched run (its pushes start no workflow by themselves). Make both required in a ruleset to enforce them.
