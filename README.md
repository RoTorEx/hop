# Hop

Hop opens a registered project in your current bash, zsh or PowerShell session. Names work across all scopes. The interactive selector groups repositories by section, and the frequent view ranks them by completed jumps.

## Install

Build and check this checkout with Cargo and Make. `make` puts compiled artifacts under `~/construction_side/hop/target`. For direct Cargo or IDE builds, set `CARGO_TARGET_DIR` to your preferred build directory.

```bash
make check
make version
./scripts/install.sh --source "$PWD"
```

A fresh Unix install creates `~/.hop/bin/hop`, `~/.hop/config.toml`, and `~/.hop/init.zsh`. The installer adds one source line to the active bash or zsh profile. Use `--no-profile` for manual activation.

```bash
source "$HOME/.hop/init.zsh"
```

For a custom self-contained install, pass `--dir` or set `HOP_INSTALL_DIR`. The command-line option takes precedence. When neither is supplied and `~/.hop` does not exist, the installer reuses an existing `~/.toolbelt/hop`. The installer marks the chosen directory with `.hop-install`.

```bash
./scripts/install.sh --source "$PWD" --dir "$HOME/.toolbelt/hop"
```

The runtime chooses `HOP_HOME` first, then the running executable's own home if it is in `~/.hop/bin` or a marked installation's `bin`, then `~/.hop`. Use an absolute `HOP_HOME` when sharing an override across working directories. Each home owns its configuration, scope, history, bridge and logs.

## Registry

Edit `config.toml` in the active home. Use absolute roots and relative items. A registered item needs a `.git` file or directory to be available. Set `jump_root = true` to register a root directory for name lookup, JSON lists, and frequent jumps.

```toml
version = 6
# scan_root = "/home/alex/workspace"
# excluded = ["/home/alex/workspace/backups"]

[[sections]]
scope = "personal"
root = "/home/alex/workspace/dev-tools"
items = ["hop", "shelve"]

[[sections]]
scope = "work"
root = "/home/alex/workspace/company"
jump_root = true
items = ["api", "services/worker"]
```

Omitting `scope` selects Personal. Register each path once. Registered parent and child destinations can share a section. Unmounted repositories retain their registration. `hop config` validates the file and displays its location. `hop scan --root <dir>` reports discoveries and unavailable entries for manual review.

### Migrate a version 5 installation

Use the rewritten binary against the directory containing the old `routing/` files and shared `config.toml`. Preview first. The optional output path must be new.

```bash
HOP_HOME="$HOME/.toolbelt/hop" "$HOME/construction_side/hop/target/release/hop" migrate
HOP_HOME="$HOME/.toolbelt/hop" "$HOME/construction_side/hop/target/release/hop" migrate --output ./hop-v6-preview.toml
```

Review the scan settings, section roots, scopes, items and root shortcuts. When ready, install the reviewed file as the chosen home's `config.toml` using your normal backup procedure. Keep write redirection away from the source settings file. The helper also accepts a single version 5 config. Earlier standalone configurations require manual conversion. Version 2 history and the default scope carry over separately.

## Navigate

| Command | Result |
| --- | --- |
| `hop` / `hop list` | Select interactively or preview the current scope |
| `hop A1` / `hop a0` | Enter the first item or the root of visible section A |
| `hop repo-name` / `hop company/api` | Jump by name across scopes or distinguish a repeated name |
| `hop ~` | Enter the active Hop home |
| `hop scopes` / `hop --set-default-scope work` | Inspect counts or choose the saved scope |
| `hop -p` / `hop -w` / `hop -a` | Choose from Personal, Work, or Archive for this invocation |
| `hop list --scope=archive` | Preview a different scope |
| `hop --frequent` / `hop 1` | Choose by frequency or enter the highest-ranked destination |
| `hop list --frequent` | Preview ranked destinations |
| `hop -c A1` / `hop --copy-path A1` | Copy a destination with the platform clipboard utility |
| `hop stats` | Show lifetime counts and interactive search durations |

The grouped view shows the section letter once in its heading and a number by each project. Enter the letter and number together or separated by a space. Esc, empty Enter, Ctrl+C and Ctrl+D cancel. Backspace edits a selector and Ctrl+U clears it. A completed directory change increments the destination's name-keyed count. The home shortcut and clipboard actions leave the count intact.

## Scripts and agents

```bash
hop path list
hop path A1
hop list --json --all-scopes
hop list --json --scope work
```

`path` takes a literal destination name, including command names and selectors. Success writes the path to stdout. An unknown, ambiguous or unavailable name produces a nonzero exit status and an empty stdout. Calling the same command through the shell function also returns the path. JSON lists include `name`, `path`, `scope`, `available` and `jump_root`. Human lists use stderr.

For a file-only consumer, read `config.toml` directly. See the [benchmark report](docs/reports/lookup-benchmark.md).

## Distribution and updates

Unix tarballs cover macOS x86_64/aarch64 and Linux x86_64/aarch64/ARMv7 armhf. Install a matching archive without a Rust toolchain, or build from a Git ref.

```bash
sh scripts/install.sh --archive ./hop-linux-armv7.tar.gz --dir "$HOME/.hop"
sh scripts/install.sh --repo RoTorEx/hop --ref main
```

`hop update` fetches the latest matching GitHub Release and refreshes the installed binary and startup file. An explicit installer `--repo owner/name` or `HOP_REPO` also selects the update source for that installation. For a private repository the installer accepts `GH_INSTALLER_TOKEN` and stores it in the chosen home as `gh-token` with mode 0600. [GitHub Releases](https://github.com/RoTorEx/hop/releases/latest)

### Windows

Use the x86_64 ZIP with Windows PowerShell 5.1 or PowerShell 7. Choose one home and put the executable in its `bin` directory. For example, after downloading the matching ZIP to the current directory:

```powershell
$hopHome = Join-Path $env:USERPROFILE '.hop'
$hopBin = Join-Path $hopHome 'bin'
New-Item -ItemType Directory -Force -Path $hopBin | Out-Null
Expand-Archive -LiteralPath '.\hop-windows-x86_64.zip' -DestinationPath $hopBin -Force
New-Item -ItemType File -Force -Path (Join-Path $hopHome '.hop-install') | Out-Null
$hopExe = Join-Path $hopBin 'hop.exe'
& $hopExe --shell-init | Out-String | Invoke-Expression
$quotedExe = "'" + $hopExe.Replace("'", "''") + "'"
Write-Output "& $quotedExe --shell-init | Out-String | Invoke-Expression"
```

Put the printed command in `$PROFILE.CurrentUserAllHosts` for startup. Create the v6 config in that home or migrate the old routing files. Use forward slashes or TOML literal strings for Windows paths. Set `scan_all_drives = true` to scan ready local fixed drives. Update a Windows installation by replacing its ZIP executable after it exits. Run the native integration test with `scripts/test-windows.ps1 -Binary <path-to-hop.exe>`.

## Release Flow

Normal verification:

```bash
make check
make version
```

One-command guarded release:

```bash
make release
make release-push
```

Use `make release VERSION=X.Y.Z` or enter the version at the prompt. Alpha, beta and rc tags use `X.Y.Z-alpha.N`, `X.Y.Z-beta.N` and `X.Y.Z-rc.N`. The command checks the release metadata and creates an annotated tag. After review, `make release-push` publishes main and that exact tag.

Pushing a `vX.Y.Z` tag publishes the archives with the version's notes from
[CHANGELOG.md](CHANGELOG.md). Linux packages cover x86_64, aarch64 and ARMv7.
macOS covers x86_64 and aarch64, and Windows covers x86_64. Pushes to `main`,
pull requests and manual workflow runs assemble the same archives. CI runs
native tests for x86_64 and aarch64 and emulated tests for ARMv7, including a
smoke test of the Linux executables from their archives. Windows verifies
scoped navigation, directory changes and history in PowerShell 5.1 and 7.

## Docs map

- Keep the repo root minimal. Prefer putting project docs under `docs/` rather than adding many root markdown files.
- `AGENTS.md` — agent router.
- `CHANGELOG.md` — release progress (if this project releases).
- `BUSINESS.md` and `business/` — product purpose and navigation rules.
- `docs/architecture/` — design truth (agents choose scope; keep schemas/diagrams/boundaries up to date).
- `docs/contracts/` — stable contracts.
- `docs/features/` — accepted feature notes.
- `docs/ideas/` — raw ideas, not roadmap.
- `docs/reports/` — reports and audits (read only when relevant).

## Commands

See `Makefile`.

## Local usage logs

See [usage logging](docs/usage-logging.md) for product events, privacy, paths,
rotation and interpretation limits.
