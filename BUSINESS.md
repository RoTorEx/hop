# Hop

Hop lets people jump to project directories by name or short code in bash, zsh, or PowerShell. Scripts and agents use the same registry to resolve a project path from any working directory.

## Registry and ownership

The user owns one version 6 `config.toml` in the active Hop home. `hop init` creates a commented example when the config path is absent. Sections group absolute roots and relative item paths. The section scope records Personal or Work ownership. Archive status and favourite status are independent flags on each destination.

The optional `[domains]` table names a short alias for each domain. The defaults are `p`, `w`, `pa` and `wa`.

Use a path string for an unmarked item. Use an inline record with `path` and the flags set to `true` for a marked item. Omitted `is_archived` and `is_starred` fields default to `false`. A section can set the same flags for its registered root when `jump_root = true`.

An item is available when its directory contains a `.git` file or directory. A registered root is available when its directory exists. An unavailable entry keeps its name and membership.

Each destination belongs to one section. Registered ancestors and descendants must belong to the same section. The user edits registrations explicitly. Scanning reports local discoveries.

## Navigation

- `hop` opens the domain picker. A domain is named by its configured alias or full name: `p` or `personal`, `w` or `work`, `pa` or `personal-archive`, and `wa` or `work-archive`. `hop w` opens the groups and destinations in Work directly. There is no default domain.
- A direct code names the domain, then the group and position, separated by a space or a slash. `hop w a1` and `hop w/a1` jump to the first item in Work group A, and `hop w a0` jumps to that group's root.
- `-s` (`--favourites`) shows available favourites with their ordinary destination codes, such as `w/a2`. `-f` (`--frequent`) ranks destinations by completed jumps. Use `hop -fs` to rank favourites, `hop -f 1` to jump to the highest-ranked destination across domains, and `hop -f w 1` for the highest in Work.
- A destination name is shared across domains. When projects share a folder name, Hop uses distinguishing trailing folders. Moving a project while retaining its name preserves its count.
- `hop -c w a1` and `hop -c w/a1` copy the selected path. The shell bridge records a jump after it enters an item or group root. Copying, cancellation, and the Hop home shortcut leave jump counts intact.

## Scripts and agents

- Use `hop path <name>` when the caller needs one path. It treats the name literally, including command names and selectors. Success writes one absolute path to stdout. Unknown, ambiguous, and unavailable names return a nonzero status with empty stdout.
- Use a filtered JSON list when the caller needs several destinations with their availability. `hop list wa --json` shows archived Work entries, and `hop list --favourites --json` shows favourites. `hop list --json` returns the full registry.
- JSON rows expose `name`, `path`, `domain`, `available`, and `jump_root`. The domain is `personal`, `work`, `personal-archive` or `work-archive`. Hop reads the favourite flag internally and applies them when selecting a view. Human lists use stderr. File-only clients can read `config.toml` directly.

## Installation and data

An explicit `HOP_HOME` selects state first. An installed binary otherwise uses its standalone or marked installation directory. Development binaries default to `~/.hop`. Installing with `--dir` lets the user keep a self-contained copy anywhere, including in a personal toolbelt.

The registry, jump history and bounded usage events stay local. The installer and the explicit Unix update command download distribution files. On Unix, a human run in a terminal checks the update source for a newer stable tag at most once a day in the background and shows a one-line notice. `HOP_NO_UPDATE_CHECK=1` turns the check off. See [navigation and ranking](business/navigation.md), [architecture](docs/architecture/overview.md) and [usage logging](docs/usage-logging.md).
