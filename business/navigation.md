# Navigation and ranking

## Which entries appear

A version 6 section has an absolute root, a list of relative descendant items, an optional `jump_root`, and a `scope` of `personal` or `work`. The scope defaults to Personal. Each item can be a path string or a record with `path`, `is_archived`, and `is_starred`. Both flags default to false. The same flags on a section apply to its registered root when `jump_root = true`. Hop validates ownership across the full registry before exposing a view. Two sections cannot share a root or a destination. A registered ancestor may contain another registered destination within its own section. Existing filesystem aliases participate in these checks.

Navigation only probes saved paths. An item needs a `.git` file or directory. A group appears in a domain when its section has an available item or an available registered root in that domain. A section with both active and archived items can appear in both domains for its scope. Set `jump_root = true` to register the root once for literal lookup, JSON lists, favourites and the frequent view. Offline entries remain registered and participate in naming. JSON lists include offline entries and their availability.

Entries in old `scope = "archive"` sections have no specified owner. Their original paths are available by name and through `hop list --all-domains --json`. `hop domains` reports the unclassified entries. Assign a known scope and add `is_archived = true` to each archived record, including a registered root when applicable.

## Choosing a destination

- The domain picker shows the fixed numbers. `1` is Personal, `2` is Work, `3` is Personal Archive, and `4` is Work Archive. Pass a number directly, as in `hop 1`, to open that domain's groups. An empty domain keeps its number and the picker accepts another choice.
- Within a domain, group roots sort by full path. Items sort by relative path with numeric runs in natural order. The first item in group A is A1, and group labels continue through Z, AA and AB. A0 enters the physical root of a visible group. A compact domain code such as `2A1` or `4AA0` selects directly. A group selector such as `A1` uses the saved default domain.
- `hop -s` (`--favourites`) opens available favourites from all domains. Add a number, as in `hop -s 2`, to show favourites from one domain. Each displayed favourite uses the code from its ordinary domain list. A marked root appears with position zero. A direct group code combined with `-s` selects a marked destination.
- `hop -f` (`--frequent`) opens the domain picker and then ranks available destinations by descending successful jumps and natural full path. `hop -fs` ranks available favourites across domains. `hop -f 1` selects the first ranked destination in the default domain, and `hop -fs 1` selects the first ranked favourite across domains.
- Compatible short flags can be combined in one argument. `hop -fsc 1` copies the first ranked favourite.
- `-V` and `--version` print the version. `--help` shows help for Hop or a subcommand. `-v` and `--verbose` write diagnostic context to stderr, including the active home, registry availability and selected jump destination when applicable.
- A direct name is resolved across the full registry. The shortest distinguishing trailing path identifies duplicate folder names. Hop accepts an exact match or one unique case-insensitive match. `hop path list`, `hop path A1` and `hop path 2A1` treat the argument as a literal destination name.
- `hop --set-default-domain work` writes `default-scope` in the current home. `hop domains` marks the default and counts registered and available repository items. Root shortcuts are separate from these counts. Select a new default explicitly if the saved value was the old Archive.
- Enter submits a selector. Esc, empty Enter, Ctrl+C and Ctrl+D cancel. Backspace removes one character and Ctrl+U clears the input. Invalid selections can be retried. Piped selectors use newline-delimited input.

## Recording jumps

`history.toml` version 2 stores a lifetime count for each name and its current or last known path. Hop uses the full path as the history name for a root without a registered destination name. When two names collide, an old count follows its registered path through disambiguation. Renaming a folder starts another identity. Moving a registered destination under the same name preserves the count, including through scope changes. Hop can read version 1 path-based history and upgrades it when recording the next successful jump. Removed destinations remain visible in stats.

A shell bridge records only after entering the selected directory. Failed changes, raw binary lookups, copying a path, cancellation and jumping to the Hop home add zero to history. An exclusive file lock and an atomic replacement serialize writers. Counts saturate at the maximum unsigned 64-bit value.

`hop stats` shows totals, individual histories and average interactive search times from retained events. Separate samples cover grouped and frequent views, selection and cancellation. One sample covers the full interactive search, including domain selection and retries. Piped input, direct lookups and clipboard actions do not produce timing samples.

## Discovery

`hop scan` reports candidates, repositories inside an existing owner, and unavailable registered paths under the scan roots. It prunes excluded directory trees and skips links, Windows junctions, hidden directories, common system directories and build outputs. An explicit `--root` takes precedence over config. A relative scan root is interpreted from the invocation directory. A moved checkout can appear as an unavailable old destination and a new candidate until its owner edits the registry. See the [usage log contract](../docs/usage-logging.md).
