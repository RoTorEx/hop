"""Compare direct TOML reads and CLI lookups in an isolated install (Python 3.11+)."""
import argparse
from collections import Counter
from contextlib import chdir
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
import tomllib


def build_fixture(user, source):
    home = user / ".hop"
    binary = home / "bin" / source.name
    binary.parent.mkdir(parents=True)
    shutil.copy2(source, binary)
    (home / ".hop-install").touch()
    sections = []
    for group in range(12):
        root = user / "workspace" / f"group-{group:02}"
        items = [f"project-{group:02}-{i}" for i in range(8)]
        items[0] = "api"
        if group == 0:
            items[1] = "editor"
        for item in items[:-1]:
            (root / item / ".git").mkdir(parents=True)
        sections.append("\n".join((
            "[[sections]]",
            "scope = " + json.dumps(("personal", "work")[group % 2]),
            "root = " + json.dumps(str(root)),
            "jump_root = " + str(group % 3 == 0).lower(),
            "is_archived = " + str(group % 6 == 0).lower(),
            "items = [" + ", ".join(
                f"{{ path = {json.dumps(item)}, is_archived = true }}" if i == 1 else json.dumps(item)
                for i, item in enumerate(items)
            ) + "]",
        )))
    (home / "config.toml").write_text("version = 6\n\n" + "\n\n".join(sections) + "\n", encoding="utf-8")
    return home, binary


def config_locations(contents):
    entries = []
    for section in tomllib.loads(contents.decode())["sections"]:
        root = Path(section["root"])
        scope = section.get("scope", "personal")

        def domain(archived):
            return f"{scope}-archive" if archived else scope

        if section.get("jump_root"):
            entries.append((root, domain(section.get("is_archived", False)), True))
        for item in section["items"]:
            if isinstance(item, str):
                entries.append((root / item, scope, False))
            else:
                entries.append((root / item["path"], domain(item.get("is_archived", False)), False))
    suffixes = {}
    counts = Counter()
    for path, _, _ in entries:
        pieces = path.parts[1:]  # omit the drive or filesystem anchor
        suffixes[path] = ["/".join(pieces[i:]) for i in reversed(range(len(pieces)))]
        counts.update(suffixes[path])
    locations = {}
    for path, domain, root in entries:
        name = next((s for s in suffixes[path] if counts[s] == 1), path.as_posix())
        locations[name] = {"domain": domain, "path": str(path), "jump_root": root}
    return locations


def available(row):
    path = Path(row["path"])
    return path.is_dir() if row.get("jump_root") else (path / ".git").exists()


def measure(fn, samples):
    timings = []
    for _ in range(samples):
        start = time.perf_counter_ns()
        fn()
        timings.append((time.perf_counter_ns() - start) / 1e6)
    return dict(first_ms=round(timings[0], 4), median_ms=round(statistics.median(timings), 4))


def run(user, home, binary, samples, encoding):
    config = home / "config.toml"
    env = dict(os.environ, HOME=str(user), USERPROFILE=str(user), NO_COLOR="1")
    env.pop("HOP_HOME", None)

    def cli(cwd, *args, check=True):
        return subprocess.run([binary, *args], env=env, cwd=cwd, capture_output=True, check=check)

    nested = user / "workspace/group-00/editor"
    result = {"platform": platform.platform(), "architecture": platform.machine(), "samples": samples,
              "binary_bytes": binary.stat().st_size, "timings": {}}
    for label, cwd in (("home", user), ("nested", nested)):
        def one(locations):
            row = locations["editor"]
            assert available(row)
            return row["path"]

        def all_rows(locations):
            return {k: (v["path"], v["domain"], v.get("jump_root", False), available(v)) for k, v in locations.items()}

        def a():
            return config_locations(config.read_bytes())

        def b_one():
            return cli(cwd, "path", "editor").stdout

        def b_all():
            return cli(cwd, "list", "--json").stdout

        # OS cache is shared. Each B invocation starts a new native process.
        actions = {"A_read": config.read_bytes, "B_one": b_one,
                   "A_one": lambda: one(a()), "B_all": b_all,
                   "A_all": lambda: all_rows(a())}
        with chdir(cwd):
            result["timings"][label] = {k: measure(f, samples) for k, f in actions.items()}
        rows = {r["name"]: (r["path"], r["domain"], r["jump_root"], r["available"]) for r in json.loads(b_all())}
        assert rows == all_rows(a())
        only_path = b_one()
        assert only_path.decode().rstrip("\r\n") == one(a()) == str(nested)
        assert cli(cwd, "path", "api", check=False).returncode != 0
        assert cli(cwd, "path", "group-01/api").returncode == 0
        assert cli(cwd, "path", "project-01-7", check=False).returncode != 0

    result["registered"] = len(rows)
    result["available"] = sum(row[3] for row in rows.values())
    payload = {"A_file": config.read_bytes(), "B_one": only_path, "B_all": b_all()}
    result["payload"] = {k: {"bytes": len(v)} for k, v in payload.items()}
    if encoding:
        import tiktoken  # Optional. Tokenization runs locally.
        tokenizer = tiktoken.get_encoding(encoding)
        for key, value in payload.items():
            result["payload"][key]["tokens"] = len(tokenizer.encode_ordinary(value.decode()))
        result["encoding"] = encoding

    old = nested.parent
    new = old.with_name("relocated")
    old.rename(new)
    config.write_text(config.read_text(encoding="utf-8").replace(json.dumps(str(old)), json.dumps(str(new))), encoding="utf-8")
    moved = str(new / "editor")
    assert cli(user, "path", "editor").stdout.decode().rstrip("\r\n") == moved
    assert config_locations(config.read_bytes())["editor"]["path"] == moved
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--samples", type=int, default=31)
    parser.add_argument("--parent", type=Path, help="directory for the disposable simulated user home")
    parser.add_argument("--encoding", help="optional local tiktoken encoding, e.g. o200k_base")
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    with tempfile.TemporaryDirectory(dir=args.parent, prefix="hop-bench-") as tmp:
        user = Path(tmp).resolve()
        home, binary = build_fixture(user, args.binary.resolve(strict=True))
        print(json.dumps(run(user, home, binary, args.samples, args.encoding), indent=2))


if __name__ == "__main__":
    main()
