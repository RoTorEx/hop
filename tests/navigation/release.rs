use super::{Workspace, ok, stdout};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

#[test]
fn release_push_keeps_unrelated_tags_local_and_requires_the_tag_at_head() {
    let w = Workspace::new();
    let checkout = w.0.join("checkout");
    let remote = w.0.join("origin.git");
    fs::create_dir(&checkout).unwrap();

    let command = |program: &str| {
        let mut command = w.command(Path::new(program));
        command
            .current_dir(&checkout)
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_AUTHOR_NAME", "Hop Tests")
            .env("GIT_AUTHOR_EMAIL", "fixtures@example.invalid")
            .env("GIT_COMMITTER_NAME", "Hop Tests")
            .env("GIT_COMMITTER_EMAIL", "fixtures@example.invalid");
        command
    };
    let git = |args: &[&str]| command("git").args(args).output().unwrap();
    let remote_path = remote.to_str().unwrap();
    ok(git(&["init", "--quiet", "--bare", remote_path]));
    ok(git(&["init", "--quiet", "--initial-branch=main"]));
    ok(git(&["remote", "add", "origin", remote_path]));
    ok(git(&["config", "push.followTags", "true"]));

    fs::write(
        checkout.join("Cargo.toml"),
        "[package]\nversion = \"1.2.3-rc.1\"\n",
    )
    .unwrap();
    ok(git(&["add", "Cargo.toml"]));
    ok(git(&["commit", "--quiet", "-m", "Release fixture"]));
    let release = stdout(git(&["rev-parse", "HEAD"]));
    ok(git(&["tag", "-a", "v1.2.3-rc.1", "-m", "Release fixture"]));
    ok(git(&["tag", "-a", "v1.2.2", "-m", "Unrelated fixture"]));

    let push = || {
        command("make")
            .env_remove("MAKEFLAGS")
            .arg("-f")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Makefile"))
            .arg("release-push")
            .output()
            .unwrap()
    };
    let remote_refs = || {
        stdout(git(&[
            "--git-dir",
            remote_path,
            "for-each-ref",
            "--format=%(refname)",
        ]))
    };

    let untracked = checkout.join("untracked");
    fs::write(&untracked, "fixture").unwrap();
    let dirty = push();
    assert!(!dirty.status.success());
    assert!(String::from_utf8_lossy(&dirty.stderr).contains("clean checkout"));
    assert!(remote_refs().is_empty());
    fs::remove_file(untracked).unwrap();

    ok(push());
    assert_eq!(remote_refs(), "refs/heads/main\nrefs/tags/v1.2.3-rc.1");
    assert_eq!(
        stdout(git(&[
            "--git-dir",
            remote_path,
            "rev-parse",
            "refs/tags/v1.2.3-rc.1^{commit}"
        ])),
        release
    );

    ok(git(&[
        "commit",
        "--quiet",
        "--allow-empty",
        "-m",
        "Unreleased change",
    ]));
    let wrong_head = push();
    assert!(!wrong_head.status.success());
    assert!(String::from_utf8_lossy(&wrong_head.stderr).contains("must identify HEAD"));
    assert_eq!(
        stdout(git(&[
            "--git-dir",
            remote_path,
            "rev-parse",
            "refs/heads/main"
        ])),
        release
    );
}

#[test]
fn release_publication_marks_only_stable_versions_as_latest() {
    let w = Workspace::new();
    let workflow = include_str!("../../.github/workflows/release.yml");
    let (_, step) = workflow
        .split_once("      - name: Publish GitHub release\n")
        .unwrap();
    let (_, run) = step.split_once("        run: |\n").unwrap();
    let script = run
        .lines()
        .map_while(|line| {
            if line.is_empty() {
                Some("")
            } else {
                line.strip_prefix("          ")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let source = w.0.join("release-source");
    let dist = w.0.join("dist");
    let calls = w.0.join("calls");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&dist).unwrap();
    fs::write(dist.join("hop-fixture.tar.gz"), "fixture").unwrap();
    fs::write(w.0.join("release-notes.md"), "Fixture notes").unwrap();
    let gh = w.0.join("gh");
    fs::write(
        &gh,
        r#"#!/bin/sh
set -eu
case "$1 $2" in
    'release view') test "$HOP_TEST_DRAFT" = 1 && printf 'true\n';;
    'release create'|'release upload'|'release edit') printf '%s\n' "$*" >> "$HOP_TEST_CALLS";;
    *) exit 99;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let publish = |tag: &str, draft: &str| {
        fs::write(&calls, "").unwrap();
        w.command(Path::new("bash"))
            .args(["-c", &script])
            .env("PATH", format!("{}:/usr/bin:/bin", w.0.display()))
            .env_remove("BASH_ENV")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env("GITHUB_REF_NAME", tag)
            .env("GITHUB_REPOSITORY", "example/hop-fixture")
            .env("HOP_TEST_DRAFT", draft)
            .env("HOP_TEST_CALLS", &calls)
            .output()
            .unwrap()
    };
    for (version, expected) in [
        ("1.2.3", &["--latest"][..]),
        ("1.2.4-rc.1", &["--prerelease", "--latest=false"][..]),
    ] {
        let tag = format!("v{version}");
        fs::write(
            source.join("Cargo.toml"),
            format!("version = \"{version}\"\n"),
        )
        .unwrap();
        for (draft, action) in [("0", "create"), ("1", "edit")] {
            ok(publish(&tag, draft));
            let log = fs::read_to_string(&calls).unwrap();
            let publication = log.lines().last().unwrap();
            assert!(
                publication.starts_with(&format!("release {action} {tag} ")),
                "{log}"
            );
            let flags: Vec<_> = publication
                .split_whitespace()
                .filter(|arg| arg.starts_with("--latest") || *arg == "--prerelease")
                .collect();
            assert_eq!(flags, expected, "{log}");
        }
    }
    assert!(!publish("v1.2.5", "0").status.success());
    assert!(fs::read_to_string(calls).unwrap().is_empty());
}
