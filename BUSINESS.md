# Hop

Hop lets people jump to project directories by name or short code in bash, zsh, or PowerShell. Scripts and agents use the same registry to resolve a project path from any working directory.

## Registry and ownership

The user owns one version 6 `config.toml` in the active Hop home. `hop init` creates a commented example when the config path is absent. Sections group absolute roots and relative item paths. The section scope records Personal or Work ownership. Archive status and favourite status are independent flags on each destination.

Use a path string for an unmarked item. Use an inline record with `path` and the flags set to `true` for a marked item. Omitted `is_archived` and `is_starred` fields default to `false`. A section can set the same flags for its registered root when `jump_root = true`. Existing configs can use `is_favourite` as an alias for `is_starred`.

An item is available when its directory contains a `.git` file or directory. A registered root is available when its directory exists. An unavailable entry keeps its name and membership.

Each destination belongs to one section. Registered ancestors and descendants must belong to the same section. The user edits registrations explicitly. Scanning reports local discoveries, and migration produces a preview of the old routing files.

## Navigation

- `hop` opens the domain picker. The fixed numbers are `1` for Personal, `2` for Work, `3` for Personal Archive, and `4` for Work Archive. `hop 1` opens the groups and destinations in Personal directly.
- A direct code combines the domain, group, and position. `hop 2A1` jumps to the first item in Work group A, and `hop 2A0` jumps to that group's root. `hop A1` uses the default domain.
- `-s` (`--favourites`) shows available favourites with their ordinary destination codes. `-f` (`--frequent`) ranks destinations by completed jumps. Use `hop -fs` to rank favourites and `hop -f 1` to jump to the highest-ranked destination in the default domain.
- A destination name is shared across domains. When projects share a folder name, Hop uses distinguishing trailing folders. Moving a project while retaining its name preserves its count.
- `hop -c A1` and `hop -c 2A1` copy the selected path. The shell bridge records a jump after it enters an item or group root. Copying, cancellation, and the Hop home shortcut leave jump counts intact.

## Scripts and agents

- Use `hop path <name>` when the caller needs one path. It treats the name literally, including command names and selectors. Success writes one absolute path to stdout. Unknown, ambiguous, and unavailable names return a nonzero status with empty stdout.
- Use a filtered JSON list when the caller needs several destinations with their availability. `hop list work-archive --json` shows archived Work entries, and `hop list --favourites --json` shows favourites. `hop list --all-domains --json` returns the full registry.
- JSON rows expose `name`, `path`, `scope`, `available`, and `jump_root`. For archived entries, `scope` is `archive`. Hop reads the flags internally and applies them when selecting a view. Human lists use stderr. File-only clients can read `config.toml` directly.

## Installation and data

An explicit `HOP_HOME` selects state first. An installed binary otherwise uses its standalone or marked installation directory. Development binaries default to `~/.hop`. Installing with `--dir` lets the user keep a self-contained copy anywhere, including in a personal toolbelt.

The registry, default domain, jump history and bounded usage events stay local. The installer and the explicit Unix update command download distribution files. See [navigation and ranking](business/navigation.md), [architecture](docs/architecture/overview.md) and [usage logging](docs/usage-logging.md).
