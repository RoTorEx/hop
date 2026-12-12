# Hop

Hop lets developers jump to a Git project by name or short code in Bash, Zsh
and PowerShell. A single local registry serves both your shell and scripts.
Use `hop api` to change directory or `hop path api` to print the registered path.

## Try it on macOS or Linux

For a fresh install with Git and stable Rust (including Cargo), build Hop and
scan its own checkout. This leaves your shell profile unchanged.

```bash
git clone https://github.com/RoTorEx/hop.git
cd hop
./scripts/install.sh --source "$PWD" --dir "$HOME/.hop" --no-profile
"$HOME/.hop/bin/hop" scan --root "$PWD"
```

Look for the checkout under `Candidate` on stderr. Scanning leaves the registry
unchanged. [Register your projects](#registry) and [enable shell navigation](#install)
to jump between them. See [Homebrew](#homebrew) or [Windows](#windows) for other
install options.

## Install

Build and check this checkout with Cargo and Make. `make` puts compiled artifacts under `~/construction_side/hop/target`. For direct Cargo or IDE builds, set `CARGO_TARGET_DIR` to your preferred build directory.

```bash
make check
make version
./scripts/install.sh --source "$PWD"
```

A fresh Unix install creates `~/.hop/bin/hop`, an example `~/.hop/config.toml`, and `~/.hop/init.zsh`. The installer adds one source line to the active bash or zsh profile. Use `--no-profile` for manual activation.

```bash
source "$HOME/.hop/init.zsh"
```

For a custom self-contained install, pass `--dir` or set `HOP_INSTALL_DIR`. The command-line option takes precedence. When neither is supplied and `~/.hop` does not exist, the installer reuses an existing `~/.toolbelt/hop`. The installer marks the chosen directory with `.hop-install`.

```bash
./scripts/install.sh --source "$PWD" --dir "$HOME/.toolbelt/hop"
```

The runtime chooses `HOP_HOME` first, then the running executable's own home if it is in `~/.hop/bin` or a marked installation's `bin`, then `~/.hop`. Use an absolute `HOP_HOME` when sharing an override across working directories. Each home owns its configuration, history, bridge and logs.

## Registry

Run `hop init` after extracting a standalone binary to create an example `config.toml` in the active home. When the file already exists, `hop init` reports its path. Uncomment and edit the example section to add your projects. Use absolute roots and relative items. A registered item needs a `.git` file or directory to be available. Set `jump_root = true` to register a root directory for name lookup, JSON lists, and frequent jumps.

```toml
version = 6
# scan_root = "/home/alex/workspace"
# excluded = ["/home/alex/workspace/backups"]

[domains]
personal = "p"
work = "w"
personal-archive = "pa"
work-archive = "wa"

[[sections]]
scope = "personal"
root = "/home/alex/workspace/dev-tools"
items = ["hop", "shelve"]

[[sections]]
scope = "work"
root = "/home/alex/workspace/company"
jump_root = true
items = [
    { path = "api", is_starred = true },
    { path = "services/worker", is_archived = true },
]
```

The optional `[domains]` table sets a short alias for each domain. Omitted keys keep the defaults shown above. An alias uses letters only and must differ from the other aliases and full domain names, ignoring case.

Use `scope = "personal"` or `scope = "work"` for a section. Omitting it selects Personal. Each repo record can set `is_archived` and `is_starred`. Both flags default to `false` for string items and for omitted fields. A section with `jump_root = true` can set those flags for its registered root. Register each path once. Registered parent and child destinations can share a section. Unmounted repositories retain their registration. `hop config` validates the file and displays its location. `hop scan --root <dir>` reports discoveries and unavailable entries for manual review.

## Navigate

A domain is named by its alias or full name: `p` or `personal`, `w` or `work`, `pa` or `personal-archive`, and `wa` or `work-archive`. Case is ignored. Separate the domain from the group code with a space or a slash. A code always needs its domain.

| Command | Result |
| --- | --- |
| `hop` | Show domain aliases and counts, choose a domain, then enter a group and position such as `a1` |
| `hop w` / `hop work` | Open the Work groups and choose a destination |
| `hop w a1` / `hop w/a1` / `hop work a1` | Enter the first item of group A in Work |
| `hop w a0` / `hop w/a0` | Enter the root of group A in Work |
| `hop repo-name` / `hop company/api` | Jump by name across domains or distinguish a repeated name |
| `hop ~` | Enter the active Hop home |
| `hop list` / `hop list w` | Preview every domain or only Work |
| `hop -s` / `hop --favourites` | Select from favourites using their domain codes, such as `w/a2` |
| `hop -s w` | Select from Work favourites |
| `hop -f` / `hop --frequent` | Choose a domain and rank its destinations by jumps |
| `hop -f 1` | Jump to the highest-ranked destination across all domains |
| `hop -f w 1` / `hop -f w/1` | Jump to the highest-ranked destination in Work |
| `hop -fs` | Rank favourites from all four domains by jumps |
| `hop -c w a1` / `hop --copy-path w/a1` | Copy the first Work path in group A |
| `hop stats` | Show lifetime counts and interactive search durations |

Use `-V` or `--version` to show the installed version and `--help` for command help. Add `-v` (`--verbose`) for diagnostics on stderr. Compatible short flags can be combined, as in `hop -fsv 1`.

The grouped view shows the section letter once in its heading and a number by each project. Enter the letter and number together or separated by a space. A domain alias or full name followed by a slash and a group code, such as `work/a1`, is a code. Other words containing a slash, such as `work/api`, are names. A domain word on its own opens that domain, so use `hop path` for a project named like a domain. A word without a domain, such as `a1`, is looked up only as a name. Esc, empty Enter, Ctrl+C and Ctrl+D cancel. Backspace edits a selector and Ctrl+U clears it. A completed directory change increments the destination's name-keyed count. The home shortcut and clipboard actions leave the count intact.

## Scripts and agents

```bash
hop path list
hop path A1
hop list --json
hop list work --json
hop list --favourites --json
```

`path` takes a literal destination name, including command names, domain aliases and codes such as `w/a1`. Success writes the path to stdout. An unknown, ambiguous or unavailable name produces a nonzero exit status and an empty stdout. Calling the same command through the shell function also returns the path. A list without a domain covers the full registry. JSON lists include `name`, `path`, `domain`, `available` and `jump_root`, where `domain` is `personal`, `work`, `personal-archive` or `work-archive`. Human lists use stderr.

For a file-only consumer, read `config.toml` directly. See the [benchmark report](docs/reports/lookup-benchmark.md).

## Distribution and updates

Unix tarballs cover macOS x86_64/aarch64 and Linux x86_64/aarch64/ARMv7 armhf. Install a matching archive without a Rust toolchain, or build from a Git ref.

```bash
sh scripts/install.sh --archive ./hop-linux-armv7.tar.gz --dir "$HOME/.hop"
sh scripts/install.sh --repo RoTorEx/hop --ref main
```

`hop update` selects the latest stable GitHub tag, verifies the published SHA-256 for its platform archive and checks the candidate version before replacing the installed binary and startup file. An explicit installer `--repo owner/name` or `HOP_REPO` also selects the update source for that installation. For a private repository the installer accepts `GH_INSTALLER_TOKEN` and stores it in the chosen home as `gh-token` with mode 0600. [GitHub Releases](https://github.com/RoTorEx/hop/releases/latest)

When a newer stable release exists, a human run in a terminal starts with one line such as `↑ Hop v0.9.2 is available (installed v0.9.1). Run hop update.` Under Homebrew it suggests `brew upgrade hop`. Hop asks the same release source as `hop update`, at most once a day, in a detached background process, so the command never waits for the network. The answer is cached in `update-check.toml` in the active home. Scripts, `hop path`, JSON lists and redirected stderr never show it. Set `HOP_NO_UPDATE_CHECK=1` to turn the check off.

### Homebrew

On macOS and Linux, install the latest release from the personal tap:

```bash
brew install RoTorEx/tap/hop
echo 'eval "$(hop --shell-init)"' >> ~/.zshrc   # or ~/.bashrc
hop init
```

The Homebrew binary uses `~/.hop` for its configuration, history and logs. Upgrade it with `brew upgrade hop`. `hop update` refuses to replace a binary that Homebrew manages. The tap refreshes its formula from the latest stable release on a schedule.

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
hop init
$quotedExe = "'" + $hopExe.Replace("'", "''") + "'"
Write-Output "& $quotedExe --shell-init | Out-String | Invoke-Expression"
```

Put the printed command in `$PROFILE.CurrentUserAllHosts` for startup. Edit `config.toml` in that home. Use forward slashes or TOML literal strings for Windows paths. Set `scan_all_drives = true` to scan ready local fixed drives. Update a Windows installation by replacing its ZIP executable after it exits. Run the native integration test with `scripts/test-windows.ps1 -Binary <path-to-hop.exe>`.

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
- `LICENSE` — MIT license.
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

## License

Hop is released under the [MIT License](LICENSE).
