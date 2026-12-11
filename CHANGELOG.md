# Project Changelog

Tracks real product and release progress.

## [Unreleased]

## [0.9.2] - 2026-12-11

- Release Hop under the MIT License. Release archives include the `LICENSE` file.

## [0.9.1] - 2026-12-11

- Announce a newer release in one line at the top of a human run, with `hop update` or `brew upgrade hop`. Hop checks the release source at most once a day in a detached background process and caches the answer in `update-check.toml`. Scripts, `hop path`, JSON lists and redirected stderr stay quiet. `HOP_NO_UPDATE_CHECK=1` turns it off.
- Install with Homebrew on macOS and Linux: `brew install RoTorEx/tap/hop`. `hop update` refuses to replace a Homebrew-managed binary and points to `brew upgrade hop`.

## [0.9.0] - 2026-12-11

- Name domains by letters instead of numbers: `p` (personal), `w` (work), `pa` (personal-archive) and `wa` (work-archive), or by their full names. Set your own aliases in the optional `[domains]` table of `config.toml`.
- Jump with the domain and code as separate words or with a slash: `hop w a1`, `hop w/a1` or `hop work a1`. Favourites show codes such as `w/A2`.
- Remove the default domain and `--set-default-domain`. A code always needs its domain. `hop -f 1` ranks across all domains, `hop -f w 1` ranks within Work, and `hop list` without a domain shows every domain.
- Retire numeric domain codes such as `2A1`. A word without a domain, such as `a1` or `12`, is looked up only as a project name.
- Remove legacy support: `hop migrate` and version 5 `routing/` files, `scope = "archive"` sections, version 1 history, the `hop domains` command (the domain picker shows the same table), and `--all-domains`/`--all-scopes` (`hop list --json` returns the full registry). The installer no longer supports releases older than the shell loader.
- JSON rows report `domain` (`personal`, `work`, `personal-archive` or `work-archive`) instead of `scope`.

## [0.8.3] - 2026-12-05

- Use `-V` or `--version` for the version, `-v` or `--verbose` for diagnostics, and `--help` for help.

## [0.8.2] - 2026-12-04

- Open a domain's groups with a number such as `hop 1`. Use `-f` for `--frequent`, `-s` for `--favourites`, and `-fs` for ranked favourites.
- Rename the `is_favourite` config key to `is_starred`.
- Create an example registry with `hop init`. Existing configs are preserved on repeated runs and reinstalls.

## [0.8.1] - 2026-12-04

- Document domain navigation, optional archive and favourite flags, and the lookup contract for scripts and agents.
- Show only enabled flags in the README registry example.

## [0.8.0] - 2026-12-04

- Pin the stable update to its release tag and verify the archive digest and binary version before replacement.
- Check the exact remote release tag and require actual changelog entries during release preparation.
- Introduce fixed Personal, Work, Personal Archive and Work Archive domains.
  Select a domain in the menu or jump directly with a code such as `2A1`.
- Add `is_archived` and `is_favourite` to registry records. Open favourites with
  `-f` and add `--frequent` to rank by successful jumps.
- Use `hop list work` to select a domain for listing and
  `--set-default-domain work` to select the default.

## [0.7.5] - 2026-12-04

- Expand regression tests for terminal styling, section-root jumps, short
  flags, clipboard copying, and shell activation.
- Verify exact release tags and prerelease publication with offline tests.

## [0.7.4] - 2026-12-03

- Add `-p`, `-w`, and `-a` as shortcuts for the Personal, Work, and Archive scopes.
- Add `-c` as a shortcut for `--copy-path`.

## [0.7.3] - 2026-12-03

- Restore position zero (`A0`, `B0`, `AA0`) for the root of every visible section across all scopes.

## [0.7.2] - 2026-12-03

- Show numeric positions in grouped project rows, with the letter in the
  section heading.
- Accept spaces in grouped selectors again and trim surrounding whitespace in
  jump arguments after trying the registered name.
- Generate the shell bridge for the running executable and show a runnable
  activation command when it is missing. Restore the terminal version styling.
- Reuse an existing `~/.toolbelt/hop` on Unix when no install directory is
  specified and `~/.hop` does not exist.

## [0.7.1] - 2026-12-02

- Restore the Hop banner, colored section and project names, aligned frequent
  counts, styled selection prompts and help headings in the terminal.

## [0.7.0] - 2026-12-02

- Consolidate registrations in version 6 TOML. Preview version 5 migration with
  `hop migrate` and select an installation explicitly with `HOP_HOME`.
- Add literal `hop path` lookups and scoped JSON lists.
  The shell bridge passes machine output through and records completed jumps.

## [0.6.2] - 2026-12-01

- Add `hop scopes` to show the default and the registered and available projects
  in each scope.
- Add `hop --set-default-scope <scope>` to choose the default for lists and
  selectors in the current Hop installation. `--scope` overrides it once.
- Preserve existing Windows Hop homes when installing release ZIPs.

## [0.6.1] - 2026-11-26

- Use `~/.hop` for new installations and keep existing Tool Belt installations usable. Custom homes keep their own routing, history, and logs.
- Install Unix release archives without Cargo. Add the selected binary directory to PowerShell's session PATH.
- Publish and update from Linux ARMv7 archives for 32-bit Raspberry Pi systems. Publish GitHub release notes from the changelog.

## [0.6.0] - 2026-11-26

- Publish native Linux x86_64 and aarch64 archives for installation and `hop update`.
- Publish the complete set of Linux, macOS and Windows archives after verifying every build.

## [0.5.1] - 2026-11-26

- Publish Windows x86_64 release ZIPs alongside the macOS archives. Verify directory jumps, scoped routing, and history on both Windows PowerShell 5.1 and PowerShell 7.

## [0.5.0] - 2026-11-23

- Key jump history by destination name so counts and the frequent view survive moving a project; path-keyed history converts on the next recorded jump and merges counts from earlier layouts. `hop stats` shows the name and last path.
- Add the optional Archive scope: `routing/archive.toml` and `--scope archive`.
- Accept a destination name as a target in any scope: `hop voxray` jumps there and the binary prints its path for scripts.

## [0.4.0] - 2026-11-21

- Store Personal and Work destinations separately in `routing/personal.toml` and `routing/work.toml`.

- Add `--scope personal|work` to navigation, with one flat owner per registered destination.
- Add read-only repository discovery through `hop scan` with progress and a candidate report.

- Add `hop stats` for total jumps, counts by destination, and local interactive search times by view and outcome.

## [0.3.20] - 2026-11-03

- Limit recursive discovery to `hop config` so normal navigation, list, help,
  and version no longer scan the project tree on startup. Restrict `--root` to
  config refreshes; navigation continues to filter unavailable saved projects.

- Limit CI and future release binaries to macOS Apple Silicon/Intel on GitHub-hosted runners; preserve existing source support and historical assets.

## [0.3.19] - 2026-10-31

- Retry usage-log lock contention using the platform error reported by fs2, preserving concurrent log writers on Windows as well as Unix.

## [0.3.18] - 2026-10-31

- Show a nested project root only through its child sector's implicit `0`, without duplicating it in the parent sector; preserve access when child repositories are unavailable.

## [0.3.17] - 2026-10-31

- Add bounded, metadata-only local product usage evidence; preserve business and recovery state.

## [0.3.16] - 2026-10-28

- Count configured workspace-root jumps without recording the Toolbelt home shortcut as a project jump.

## [0.3.15] - 2026-10-28

- Toolbelt migration: use `~/.toolbelt/<name>` for custom installations and update project-path references where applicable.

## [0.3.14] - 2026-10-14

### Fixed

- Hide sections without available Git projects in navigation and `hop list`,
  assigning consecutive selector labels to visible sections while retaining
  unavailable projects in the config.

## [0.3.13] - 2026-10-09

### Fixed

- Esc immediately cancels interactive selection in default, frequent, and
  copy-path modes without waiting for Enter or changing the shell directory.

## [0.3.12] - 2026-10-08

### Added

- Select a sector's root directory with position zero (`A0`, `B0`, `AA0`),
  including empty sectors, in interactive, direct, and copy-path modes.

## [0.3.11] - 2026-10-06

### Fixed

- Sort all sections by full root path and items within each section by relative
  path, including nested components, using natural alphanumeric order. Config
  generation, refresh, list rendering, and selectors now share this order,
  including when the input config is manually reordered.

## [0.3.10] - 2026-10-06

### Fixed

- `hop config` groups projects by their immediate parent directory instead of
  inserting them into a broader ancestor section. Existing nested entries are
  regrouped automatically; configured paths, exclusions, unavailable projects,
  and the relative order of existing roots are preserved.

## [0.3.9] - 2026-09-26

### Fixed

- Verify excluded project paths using a native absolute path on Windows too.

## [0.3.8] - 2026-09-26

### Fixed

- `hop config` discovers and adds new Git projects to existing explicit sections,
  including projects created after the version 4 config was first generated.
  Existing entries and section order are preserved; `excluded` keeps deliberate
  omissions hidden across refreshes.

## [0.3.7] - 2026-09-14

### Changed

- Sort every explicit section's items alphanumerically by full project path.

## [0.3.6] - 2026-09-14

### Changed

- Config format 4 replaces the generated flat project list with explicit,
  ordered `root + items` sections. Items may name descendants at any depth;
  omitted projects remain hidden, and `hop config` preserves manual version 4
  choices while still generating new configs and migrating versions 1–3.

## [0.3.5] - 2026-09-09

### Changed

- On Windows, `hop config` now discovers projects across all ready local fixed
  disks automatically, skipping system folders. All-disk configs use the saved
  project list during navigation instead of rescanning disks on every command.
- Config format 3 records all-disk discovery; existing config formats remain
  readable, and `--root` still selects a single directory.

### Added

- Windows x86_64 release ZIP with `hop.exe`, PowerShell shell integration,
  user-profile storage, clipboard support, and download/build instructions.
- Build preflight on pushes, pull requests, and manual workflow runs, including
  native Rust tests and Windows PowerShell 5.1/7 navigation smoke tests.

## [0.3.4] - 2026-09-05

### Fixed

- Kept GitHub Actions release builds in the runner workspace instead of using
  the developer-specific Cargo target directory.

## [0.3.3] - 2026-09-05

### Changed

- Excluded `construction_side` from project discovery so build workspaces and
  cloned dependencies do not appear as projects.
- Routed direct Cargo and IDE build output to
  `~/construction_side/hop/target`.

## [0.3.2] - 2026-08-25

### Added

- Added `hop list` and `hop list --frequent` for printing either project view
  without entering interactive selection mode.

## [0.3.1] - 2026-08-24

### Added

- Added `hop --frequent` with a flat numeric project list ranked by successful
  jump count.
- Added private local jump history that is updated by the shell bridge only
  after a successful directory change.

## [0.3.0] - 2026-08-22

### Changed

- Renamed the project, crate, executable, shell command, installation home,
  environment variables, repository links, and release artifacts to Hop.
- Added `make install-local` for installing a verified local checkout.
- Hardened `make release-push` to verify `main` and the current version tag
  before pushing.

## [0.2.9] - 2026-08-18

### Changed

- Sort sectors by their full path instead of the parent directory name.

## [0.2.8] - 2026-08-18

### Changed

- Show a trailing slash on the sector location in the project list (for
  example `(~/Documents/WorkSpace/)`).

## [0.2.7] - 2026-07-30

### Changed

- Warn on every non-config command when the configured project tree is stale,
  and make `hop config` record the scan root while removing paths that are no
  longer discovered there.

## [0.2.6] - 2026-07-14

### Changed

- Reduced shell profile setup to one ordinary source line; the sourced bridge
  now owns idempotent PATH setup and same-shell directory changes.
- Moved the installed executable to `~/.x-cli-hop/bin/hop` and added a
  migration that removes only known legacy profile entries and the old
  root-level binary while preserving config, tokens, and caches.
- Updated self-update path discovery to support both the legacy root-level
  executable and the new `bin/` layout.
- Limited automatic profile edits to the active bash or zsh profile instead of
  touching multiple profiles or writing bash/zsh syntax into `.profile`.

## [0.2.5] - 2026-07-14

### Changed

- Reduced managed shell profile integration to one sourced bridge file and
  moved all CLI argument handling back into the Rust executable.
- Made the shell bridge call the absolute installed binary, keep PATH updates
  idempotent, validate destinations, and refresh during `hop update`.
- Added a narrow installer migration for unmarked PATH and `j()` snippets from
  early Hop installations.
- Added an explicit `~/.x-cli-hop` PATH export that can live alongside the
  other installed CLI tools while the small shell bridge remains separately
  managed.

### Fixed

- Raw interactive executable use now explains why it cannot change the parent
  shell instead of silently leaving the user in the original directory.

## [0.2.4] - 2026-07-12

### Changed

- Removed the `j` shorthand and made `hop` the only installed shell command.
  New shell integration removes legacy `j` aliases and functions.

## [0.2.3] - 2026-07-12

### Fixed

- Made both installed shell commands, `j` and `hop`, change the current
  directory in jump mode while preserving direct dispatch for CLI commands.
- Preserved successful exit status for shell-wrapped modes that intentionally
  produce no destination path.

## [0.2.2] - 2026-06-17

### Added

- Added macOS x86_64 and aarch64 release artifacts and `hop update` support.

## [0.2.1] - 2026-06-17

### Fixed

- Fixed generated shell integration so stale `hop()` shell functions and
  `j` aliases from older installs no longer intercept `hop config` or
  wrapped `j` commands.

## [0.2.0] - 2026-06-14

### Added

- Added `hop config` to maintain `~/.x-cli-hop/config.toml` and let users
  hide projects by editing `active = false`.
- Added `hop ~` as a shortcut to the hop home directory.

### Changed

- Config projects are now written in alphanumeric path order.
- Normal jump mode now requires `~/.x-cli-hop/config.toml` instead of
  falling back to a full `$HOME` scan.

## [0.1.5] - 2026-05-22

### Added

- Added `GH_INSTALLER_TOKEN` support for authenticated installs and token-backed
  `hop update` downloads.

## [0.1.4] - 2026-05-21

### Changed

- Standardized the Makefile release flow and Cargo build artifact path against
  the refreshed Vibecoding Kernel rules.
- Moved help and version output to stderr so stale shell wrappers cannot treat
  that text as a jump path.

### Added

- Added `-v` as a version alias.

## [0.1.3] - 2026-05-21

### Added

- Added `make version` as the standard repo command for checking the CLI
  version.

### Fixed

- Fixed the `j` shell wrapper so help, version, shell-init, and update commands
  run directly instead of being treated as jump paths.

## [0.1.2] - 2026-05-21

### Added

- Added `hop update` to update the current executable from the latest GitHub
  release.
- Added Linux aarch64 release binaries for updater support on ARM hosts.

## [0.1.1] - 2026-05-21

### Added

- Added direct target selection with `hop <target>` and shell wrapper support
  for `j <target>`.
- Added `--copy-path` to copy the selected project path instead of jumping.

## [0.1.0] - 2026-05-16

### Added

- Packaged the raw navigator as a Cargo-based Rust CLI.
- Added a GitHub installer that builds from source into `~/.x-cli-hop`.
- Added release bump, tag, publish, and GitHub Actions binary build workflow.
- Added a plain one-command release flow that follows the project release rules.
