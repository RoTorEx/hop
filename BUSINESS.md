# Hop

Hop lets someone working in bash, zsh or PowerShell choose a registered directory and enter it in their current shell. Agents can query the same registry from any working directory.

## Registry and ownership

The user owns one version 6 `config.toml` in the active Hop home. Its sections group absolute roots and relative item paths under Personal or Work. A registered destination can be marked archived or favourite. An item becomes available when its directory contains a `.git` marker. A section can also register its root as a shortcut to an existing directory. An unavailable entry keeps its name and membership.

Each destination belongs to one section. Registered ancestors and descendants must belong to the same section. The user edits registrations explicitly. Scanning reports local discoveries, and migration produces a preview of the old routing files.

## Navigation

- Interactive navigation begins with a fixed domain number and then offers the groups in that domain. A direct code combines the domain, group and position. The favourite view keeps those codes, and the frequent view ranks available destinations by successful jumps.
- A destination name is shared across domains. When projects share a folder name, Hop uses distinguishing trailing folders. Moving a project while retaining its name preserves its count.
- A successful jump means the shell completed its directory change. The bridge records that outcome. Selection, cancellation, copying and the Hop home shortcut have separate semantics.
- Human output uses stderr. Scripts get a path from `hop path <name>` and registry records from `hop list --json`. File-only clients can read `config.toml` directly.

## Installation and data

An explicit `HOP_HOME` selects state first. An installed binary otherwise uses its standalone or marked installation directory. Development binaries default to `~/.hop`. Installing with `--dir` lets the user keep a self-contained copy anywhere, including in a personal toolbelt.

The registry, default domain, jump history and bounded usage events stay local. The installer and the explicit Unix update command download distribution files. See [navigation and ranking](business/navigation.md), [architecture](docs/architecture/overview.md) and [usage logging](docs/usage-logging.md).
