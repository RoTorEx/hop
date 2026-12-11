# Navigation and ranking

## Which entries appear

A version 6 section has an absolute root, a list of relative descendant items, an optional `jump_root`, and a `scope` of `personal` or `work`. The scope defaults to Personal. Each item can be a path string or a record with `path`, `is_archived`, and `is_starred`. Both flags default to false. The same flags on a section apply to its registered root when `jump_root = true`. Hop validates ownership across the full registry before exposing a view. Two sections cannot share a root or a destination. A registered ancestor may contain another registered destination within its own section. Existing filesystem aliases participate in these checks.

Navigation only probes saved paths. An item needs a `.git` file or directory. A group appears in a domain when its section has an available item or an available registered root in that domain. A section with both active and archived items can appear in both domains for its scope. Set `jump_root = true` to register the root once for literal lookup, JSON lists, favourites and the frequent view. Offline entries remain registered and participate in naming. JSON lists include offline entries and their availability.

Entries in old `scope = "archive"` sections have no specified owner. Their original paths are available by name and through `hop list --all-domains --json`. `hop domains` reports the unclassified entries. Assign a known scope and add `is_archived = true` to each archived record, including a registered root when applicable.

The optional `[domains]` table sets the alias for `personal`, `work`, `personal-archive` and `work-archive`. The defaults are `p`, `w`, `pa` and `wa`, and an omitted key keeps its default. An alias contains only ASCII letters. It must differ, ignoring case, from the other aliases and from the other domains' full names.

## Choosing a destination

- The domain picker shows each domain's alias. A domain is named by its alias or full name, ignoring case. Pass one directly, as in `hop w` or `hop work`, to open that domain's groups. An empty domain keeps its alias and the picker accepts another choice. There is no default domain.
- Within a domain, group roots sort by full path. Items sort by relative path with numeric runs in natural order. The first item in group A is A1, and group labels continue through Z, AA and AB. A0 enters the physical root of a visible group. A direct code names the domain and then the group selector, separated by whitespace or a slash: `hop w a1`, `hop w/a1`, `hop work a1` and `hop wa/aa0` select directly. A domain word followed by a slash is a code only when the rest is a group selector, so `work/api` stays a name.
- A word that is not a domain or a code is looked up as a name, including code-shaped and numeric words such as `a1` or `12`. When no name matches, Hop explains the new form. The retired `2a1` form names its replacement, such as `hop w a1`.
- `hop -s` (`--favourites`) opens available favourites from all domains. Add a domain, as in `hop -s w`, to show favourites from one domain. Each displayed favourite uses the code from its ordinary domain list with its alias, such as `w/A2`. A marked root appears with position zero. Within one domain's favourites the domain may be omitted. A direct code combined with `-s` selects a marked destination.
- `hop -f` (`--frequent`) opens the domain picker and then ranks available destinations by descending successful jumps and natural full path. `hop -f w` ranks Work directly. `hop -f 1` selects the first ranked destination across all domains, `hop -f w 1` or `hop -f w/1` the first in Work, and `hop -fs 1` the first ranked favourite across domains. Unclassified legacy entries are not ranked.
- `hop list` without a domain shows every domain that has available destinations. `hop list --json` without a domain returns the full registry, as does `--all-domains`.
- Compatible short flags can be combined in one argument. `hop -fsc 1` copies the first ranked favourite.
- `-V` and `--version` print the version. `--help` shows help for Hop or a subcommand. `-v` and `--verbose` write diagnostic context to stderr, including the active home, registry availability and selected jump destination when applicable.
- A direct name is resolved across the full registry. The shortest distinguishing trailing path identifies duplicate folder names. Hop accepts an exact match or one unique case-insensitive match. `hop path list`, `hop path w` and `hop path w/a1` treat the argument as a literal destination name.
- `hop domains` shows each alias and counts registered and available repository items. Root shortcuts are separate from these counts. Earlier releases saved a default domain in `default-scope`. Hop ignores that file.
- Enter submits a selector. Esc, empty Enter, Ctrl+C and Ctrl+D cancel. Backspace removes one character and Ctrl+U clears the input. Invalid selections can be retried. Piped selectors use newline-delimited input.

## Recording jumps

`history.toml` version 2 stores a lifetime count for each name and its current or last known path. Hop uses the full path as the history name for a root without a registered destination name. When two names collide, an old count follows its registered path through disambiguation. Renaming a folder starts another identity. Moving a registered destination under the same name preserves the count, including through scope changes. Hop can read version 1 path-based history and upgrades it when recording the next successful jump. Removed destinations remain visible in stats.

A shell bridge records only after entering the selected directory. Failed changes, raw binary lookups, copying a path, cancellation and jumping to the Hop home add zero to history. An exclusive file lock and an atomic replacement serialize writers. Counts saturate at the maximum unsigned 64-bit value.

`hop stats` shows totals, individual histories and average interactive search times from retained events. Separate samples cover grouped and frequent views, selection and cancellation. One sample covers the full interactive search, including domain selection and retries. Piped input, direct lookups and clipboard actions do not produce timing samples.

## Discovery

`hop scan` reports candidates, repositories inside an existing owner, and unavailable registered paths under the scan roots. It prunes excluded directory trees and skips links, Windows junctions, hidden directories, common system directories and build outputs. An explicit `--root` takes precedence over config. A relative scan root is interpreted from the invocation directory. A moved checkout can appear as an unavailable old destination and a new candidate until its owner edits the registry. See the [usage log contract](../docs/usage-logging.md).
