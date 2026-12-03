# Navigation and ranking

## Which entries appear

A version 6 section has an absolute root, a list of relative descendant items, an optional `jump_root`, and a scope that defaults to Personal. The three scopes are Personal, Work and Archive. Hop validates ownership across all scopes before exposing a view. Two sections cannot share a root or a destination. A registered ancestor may contain another registered destination within its own section. Existing filesystem aliases participate in these checks.

Navigation only probes saved paths. An item needs a `.git` file or directory. A section appears in the grouped view when it has an available item or an available registered root. Hop assigns consecutive labels to these sections. Set `jump_root = true` to register the root for literal lookup, JSON lists, and the frequent view. Offline entries remain registered and participate in naming. `hop list --json` includes offline entries and their availability.

## Choosing a destination

- Section roots sort by their full paths. Items sort by relative path, with numeric runs in natural order. The first item in section A is A1. Sector labels continue through Z, AA and AB. A0 selects the directory of section A whenever that section appears in the grouped view and its root exists.
- `hop --frequent` uses numeric positions starting at 1. All available items and enabled roots in the active scope sort by descending jumps and then by natural full path. A numeric argument is a frequent position.
- A direct name resolves across all three scopes. The shortest distinguishing trailing path identifies duplicate folder names. Hop accepts an exact match or one unique case-insensitive match. `hop path list`, `hop path A1` and `hop path 12` treat the argument as a literal destination name.
- `hop --scope=work` or `hop --scope work` overrides the stored default for a single invocation. The shortcuts `-p`, `-w`, and `-a` select Personal, Work, and Archive. Use one scope option per invocation. `hop --set-default-scope work` writes `default-scope` in the current home. `hop scopes` marks the default and counts registered and available repository items. Root shortcuts are separate from these counts.
- Enter submits a selector. Esc, empty Enter, Ctrl+C and Ctrl+D cancel. Backspace removes one character and Ctrl+U clears the input. Invalid selections can be retried. Piped selectors use newline-delimited input.

## Recording jumps

`history.toml` version 2 stores a lifetime count for each name and its current or last known path. Hop uses the full path as the history name for a root without a registered destination name. When two names collide, an old count follows its registered path through disambiguation. Renaming a folder starts another identity. Moving a registered destination under the same name preserves the count, including through scope changes. Hop can read version 1 path-based history and upgrades it when recording the next successful jump. Removed destinations remain visible in stats.

A shell bridge records only after entering the selected directory. Failed changes, raw binary lookups, copying a path, cancellation and jumping to the Hop home add zero to history. An exclusive file lock and an atomic replacement serialize writers. Counts saturate at the maximum unsigned 64-bit value.

`hop stats` shows totals, individual histories and average interactive search times from retained events. Separate samples cover grouped and frequent views, selection and cancellation. The timer spans invalid attempts in the same prompt. Piped input, direct lookups and clipboard actions do not produce timing samples.

## Discovery

`hop scan` reports candidates, repositories inside an existing owner, and unavailable registered paths under the scan roots. It prunes excluded directory trees and skips links, Windows junctions, hidden directories, common system directories and build outputs. An explicit `--root` takes precedence over config. A relative scan root is interpreted from the invocation directory. A moved checkout can appear as an unavailable old destination and a new candidate until its owner edits the registry. See the [usage log contract](../docs/usage-logging.md).
