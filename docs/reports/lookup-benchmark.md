# Registry lookup benchmark

Measured on 2026-12-02. Use **`hop path <name>` as the primary harness command** wherever the client permits it. One successful lookup returned the checked destination in 25 tokens. It also reported ambiguous names and missing projects through its exit status. Use `hop list --json --all-scopes` when a tool needs current availability for the entire registry. For a model reading the complete registry into context, the source TOML had the smallest payload. Candidate C (`hop index` / `index.json`) was subsequently removed because it was 3.7x larger in tokens than `config.toml` and became stale after config edits.

## Latency and context

The macOS 27.0.1 arm64 release binary was 1,197,136 bytes. The disposable home contained 12 sections across three scopes, with 96 repository items and four enabled section roots. Of the 100 destinations, 88 were available. Each timing is the median of 41 samples in milliseconds.

| Interface and operation | From home | From nested repo | Bytes entering context | Tokens |
| --- | ---: | ---: | ---: | ---: |
| A · Read TOML, resolve one, check availability | 1.336 | 0.925 | 3,102 | 1,117 |
| A · Read TOML, resolve and check all | 2.522 | 3.776 | 3,102 | 1,117 |
| B · `hop path editor` | 11.080 | 13.112 | 79 | 25 |
| B · `hop list --json --all-scopes` | 8.878 | 8.903 | 16,862 | 5,106 |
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

Reproduce with Python 3.11+ and `python3 scripts/bench-lookup.py --binary <release-binary> --samples 41 --encoding o200k_base`. Token counting requires `tiktoken` (0.13.0 in this run). Omit `--encoding` for standard-library timing and byte counts. Windows, Linux and Intel macOS measurements are pending. CI runs the same fixture on five native targets and exercises packaged ARMv7 lookup under QEMU. [Benchmark script](../../scripts/bench-lookup.py) · [CI matrix](../../.github/workflows/release.yml)
