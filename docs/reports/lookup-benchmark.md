# Registry lookup benchmark

Measured on 2026-12-02. Use **`hop path <name>` as the primary harness command** wherever the client permits it. One successful lookup returned the checked destination in 25 tokens. It also reported ambiguous names and missing projects through its exit status. Use `hop list --json --all-scopes` when a tool needs current availability for the entire registry. For a model reading the complete registry into context, the source TOML had the smallest payload. Candidate C (`hop index` / `index.json`) was subsequently removed because it was 3.7x larger in tokens than `config.toml` and became stale after config edits.

## Latency and context

The macOS 27.0.1 arm64 release binary was 1,197,136 bytes. The disposable home contained 12 sections across three scopes, with 96 repository items and four enabled section roots. Of the 100 destinations, 88 were available. Each timing is the median of 41 samples in milliseconds.

| Interface and operation | From home | From nested repo | Bytes entering context | Tokens |
| --- | ---: | ---: | ---: | ---: |
| A · Read TOML, resolve one, check availability | 1.336 | 0.925 | 3,102 | 1,117 |
| A · Read TOML, resolve and check all | 2.522 | 3.776 | 3,102 | 1,117 |
| B · `hop path editor` | 11.080 | 13.112 | 79 | 25 |
| B · `hop list --json` (measured as `--all-scopes`) | 8.878 | 8.903 | 16,862 | 5,106 |
| C · Read index, resolve one, check availability | 0.159 | 0.046 | 12,722 | 4,121 |
| C · Read index and check all | 1.736 | 0.954 | 12,722 | 4,121 |

Every CLI sample started a fresh process and validated the registry. The first point lookup took 18.052 ms from home and 14.627 ms from the repo. A and C ran in an existing Python process. Median file reads alone took 0.069/0.051 ms for TOML and 0.014/0.014 ms for JSON (home/repo). OS caches stayed enabled. Token counts use `o200k_base` on whole-file reads or CLI stdout. They exclude prompts and tool framing. A client that filters a file locally can return only the selected path.

All three interfaces agreed on every destination. Twelve items shared the leaf name `api`. The CLI rejected the bare name, accepted `group-01/api`, and failed for an unavailable item. Moving a section and editing its root immediately changed A and B. C returned the old path until `hop index` regenerated it.

## Client access on macOS

| Client and test configuration | From the synthetic home | From the nested project |
| --- | --- | --- |
| Codex 0.172.0, native read-only sandbox | Shell could read both files and run the point lookup | Same results |
| Claude Code 2.1.332, headless Read and Bash | Both file reads worked. The command required permission. | Both file reads required permission outside the workspace. Granting the exact point command returned the path. |
| Gemini CLI 0.71.1, headless trusted workspace | Both file reads worked. Granting the exact shell command enabled the lookup. | File reads were outside the workspace. The same command grant returned the path. |

Claude also returned the path with the exact command grant from home. Gemini initially required workspace trust to launch headless in either directory. The probes exercised installed clients with disposable profiles. Claude used a loopback model responder and Gemini replayed fixed tool requests. Other profiles and grants can give different results.

## Cross-platform runs and reproduction

The same 100-destination fixture passed in an arm64 Debian container. Median times for `hop path editor` were 4.36 ms from home and 3.89 ms from the nested project over 41 samples. With 11 samples on hosted runners, Linux aarch64 took 2.09 and 2.30 ms and Intel macOS took 19.18 and 19.02 ms. ARMv7 executed the packaged lookup and JSON list under QEMU. [Hosted benchmark and archive checks](https://github.com/RoTorEx/hop/actions/runs/46922090163)

After the index was retired, the two retained interfaces agreed on all 100 destinations on each native runner. Median point lookups in milliseconds (11 samples each) included the availability check. ARMv7 ran the functional check under emulation. [Cross-platform run](https://github.com/RoTorEx/hop/actions/runs/46923978027)

| Target | TOML from home | TOML from repo | CLI from home | CLI from repo |
| --- | ---: | ---: | ---: | ---: |
| Linux aarch64 | 1.49 | 1.47 | 2.21 | 2.08 |
| Linux x86_64 | 2.03 | 3.97 | 3.08 | 3.29 |
| macOS aarch64 | 1.33 | 1.42 | 6.71 | 6.98 |
| macOS x86_64 | 7.23 | 7.44 | 20.94 | 21.84 |
| Windows x86_64 | 2.47 | 2.42 | 21.94 | 21.86 |

To reproduce the three-candidate experiment, use the script and release-mode binary from commit `3c13901`. The current script compares the two retained interfaces. Run `python3 scripts/bench-lookup.py --binary <release-binary> --samples 41 --encoding o200k_base` with Python 3.11+. Token counting requires `tiktoken` (0.13.0 in this run). Omit `--encoding` for standard-library timing and byte counts. CI runs the home and nested fixture on five native targets. [Original three-candidate script](https://github.com/RoTorEx/hop/blob/3c139016f41a8da4249995abba4840b4e41e69b7/scripts/bench-lookup.py) · [Current script](../../scripts/bench-lookup.py) · [CI matrix](../../.github/workflows/release.yml)
