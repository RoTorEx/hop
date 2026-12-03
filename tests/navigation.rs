use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

#[cfg(unix)]
#[path = "navigation/release.rs"]
mod release;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "navigation/terminal.rs"]
mod terminal;

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT_WORKSPACE: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "hop-navigation-{}-{}-{}",
            std::process::id(),
            NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        let root = fs::canonicalize(root).unwrap();
        Self(root)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        self.run_binary(Path::new(env!("CARGO_BIN_EXE_hop")), args)
    }

    fn command(&self, binary: &Path) -> Command {
        let mut command = Command::new(binary);
        command
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("USERPROFILE", &self.0)
            .env_remove("HOP_HOME")
            .env_remove("HOP_SHELL_BINARY")
            .env("NO_COLOR", "1");
        command
    }

    fn run_binary(&self, binary: &Path, args: &[&str]) -> std::process::Output {
        self.command(binary).args(args).output().unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn stats_use_recorded_jumps_and_retained_search_events() {
    let workspace = Workspace::new();
    let stats = || workspace.run(&["stats", "--no-color"]);
    let empty = stats();
    assert!(empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stderr).contains("Total successful jumps: 0"));

    let destination = workspace.0.join("project");
    fs::create_dir_all(destination.join(".git")).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let output = workspace.run(&["--record-jump", destination.to_str().unwrap()]);
                assert!(output.status.success(), "{output:?}");
            });
        }
    });
    // History remains visible after a project disappears.
    fs::remove_dir_all(&destination).unwrap();

    let logs = workspace.0.join(".hop/logs");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let search = |mode, result, duration, epoch_seconds| {
        serde_json::json!({
            "action": "project_search",
            "result": result,
            "fields": {"mode": mode},
            "duration_ms": duration,
            "epoch_seconds": epoch_seconds,
        })
    };
    fs::write(
        logs.join("events.jsonl.1"),
        format!(
            "{}\n{}\n{}\n",
            search("default", "selected", 500, now),
            search("default", "selected", 20_000, now - 91 * 86400),
            search("frequent", "canceled", 1500, now),
        ),
    )
    .unwrap();

    let output = stats();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    let report = String::from_utf8(output.stderr).unwrap();
    assert!(report.contains("Total successful jumps: 8"), "{report}");
    assert!(
        report.contains(&format!("8  project  {}", destination.display())),
        "{report}"
    );
    assert!(
        report.contains("default, selected: 1 searches, 0.50 s average"),
        "{report}"
    );
    assert!(
        report.contains("frequent, canceled: 1 searches, 1.50 s average"),
        "{report}"
    );
}

fn ok(output: std::process::Output) -> std::process::Output {
    assert!(output.status.success(), "{output:?}");
    output
}

fn stdout(output: std::process::Output) -> String {
    String::from_utf8(ok(output).stdout)
        .unwrap()
        .trim_end_matches(['\r', '\n'])
        .to_owned()
}

fn install_test_binary(path: &Path) {
    let source = env!("CARGO_BIN_EXE_hop");
    // A concurrent Unix fork can inherit a writable executable descriptor until exec.
    // The copy process exits with every writer closed before the test runs the file.
    #[cfg(unix)]
    ok(Command::new("cp").arg(source).arg(path).output().unwrap());
    #[cfg(windows)]
    fs::copy(source, path).unwrap();
}

fn routes(root: &Path, scope: &str, jump_root: bool, items: &[&str]) -> String {
    format!(
        "[[sections]]\nscope={}\nroot={}\njump_root={jump_root}\nitems={}\n",
        serde_json::json!(scope),
        serde_json::json!(root),
        serde_json::json!(items)
    )
}

fn save(home: &Path, sections: &[String]) -> PathBuf {
    fs::create_dir_all(home).unwrap();
    let config = home.join("config.toml");
    fs::write(&config, format!("version = 6\n{}", sections.join("\n"))).unwrap();
    config
}

#[test]
fn single_registry_drives_jumps_literal_lookup_and_scoped_json() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let p = w.0.join("personal");
    let work = w.0.join("work");
    for name in ["repo-10", "repo-2", "A1", "list", "12", "web/api"] {
        fs::create_dir_all(p.join(name).join(".git")).unwrap();
    }
    fs::create_dir_all(work.join("api/.git")).unwrap();
    fs::create_dir(p.join("offline")).unwrap();
    let config = save(
        &home,
        &[
            routes(&work, "work", true, &["api"]),
            routes(
                &p,
                "personal",
                false,
                &[
                    "repo-10", "repo-2", "A1", "list", "12", "web/api", "offline",
                ],
            ),
        ],
    );
    let original = fs::read(&config).unwrap();
    assert_eq!(stdout(w.run(&["a1"])), p.join("12").to_str().unwrap());
    assert_eq!(
        stdout(w.run(&["--scope=work", "A0"])),
        work.to_str().unwrap()
    );
    assert_eq!(
        stdout(w.run(&["--scope", "work", "RePo-2"])),
        p.join("repo-2").to_str().unwrap()
    );
    for name in ["A1", "12", "list"] {
        assert_eq!(
            stdout(w.run(&["path", name])),
            p.join(name).to_str().unwrap()
        );
    }
    assert_eq!(
        stdout(w.run(&["path", "WEB/API"])),
        p.join("web/api").to_str().unwrap()
    );
    for name in ["api", "offline", "absent"] {
        let o = w.run(&["path", name]);
        assert!(!o.status.success() && o.stdout.is_empty(), "{o:?}");
    }
    let unavailable = w.run(&["offline"]);
    assert!(!unavailable.status.success() && unavailable.stdout.is_empty());
    let json = ok(w.run(&["list", "--all-scopes", "--json"]));
    assert!(json.stderr.is_empty());
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(entries.len(), 9);
    assert_eq!(
        entries.iter().find(|e| e["name"] == "offline").unwrap()["available"],
        false
    );
    assert!(entries.iter().all(|e| e.as_object().unwrap().len() == 5));
    assert_eq!(
        serde_json::from_str::<Vec<serde_json::Value>>(&stdout(w.run(&[
            "--scope=work",
            "list",
            "--json"
        ])))
        .unwrap()
        .len(),
        2
    );
    let list = ok(w.run(&["list"]));
    assert!(list.stdout.is_empty());
    let ui = String::from_utf8(list.stderr).unwrap();
    assert!(ui.find("repo-2").unwrap() < ui.find("repo-10").unwrap());
    assert!(!ui.contains("offline"));
    assert_eq!(fs::read(config).unwrap(), original);
    assert!(!home.join("history.toml").exists());
}

#[test]
fn zero_selects_the_visible_section_root_in_every_scope() {
    let w = Workspace::new();
    let personal = w.0.join("personal");
    let work = personal.join("work");
    let archive = personal.join("archive");
    let sections = [
        ("personal", &personal),
        ("work", &work),
        ("archive", &archive),
    ];
    let routes = sections.map(|(scope, root)| {
        fs::create_dir_all(root.join("repo/.git")).unwrap();
        format!(
            "[[sections]]\nscope = \"{scope}\"\nroot = {}\nitems = ['repo']\n",
            serde_json::json!(root)
        )
    });
    save(&w.0.join(".hop"), &routes);

    for ((scope, root), short) in sections.into_iter().zip(["-p", "-w", "-a"]) {
        assert_eq!(
            stdout(w.run(&["--scope", scope, "a0"])),
            root.to_str().unwrap()
        );
        assert_eq!(stdout(w.run(&[short, "a0"])), root.to_str().unwrap());
        assert_eq!(
            stdout(w.run(&["--scope", scope, "A1"])),
            root.join("repo").to_str().unwrap()
        );
        assert_eq!(
            stdout(w.run(&[short, "1"])),
            root.join("repo").to_str().unwrap()
        );
        assert_eq!(
            stdout(w.run(&["list", "--json", short])),
            stdout(w.run(&["--scope", scope, "list", "--json"]))
        );
    }
    assert_eq!(
        stdout(w.run(&["1"])),
        personal.join("repo").to_str().unwrap()
    );
    assert!(!w.0.join(".hop/default-scope").exists());
}

#[test]
fn root_selectors_follow_visible_section_labels_past_z() {
    let w = Workspace::new();
    let offline = w.0.join("section-00");
    let mut sections = vec![routes(&offline, "personal", true, &["offline"])];
    for index in 1..=27 {
        let root = w.0.join(format!("section-{index:02}"));
        if index == 2 {
            fs::create_dir(&root).unwrap();
            sections.push(routes(&root, "personal", true, &[]));
        } else {
            fs::create_dir_all(root.join("repo/.git")).unwrap();
            sections.push(routes(&root, "personal", false, &["repo"]));
        }
    }
    save(&w.0.join(".hop"), &sections);

    let listing = String::from_utf8(ok(w.run(&["list"])).stderr).unwrap();
    assert!(!listing.contains("section-00"), "{listing}");
    for (heading, selector, index) in [("B", "b0", 2), ("AA", " aA 0 ", 27)] {
        let section = format!("section-{index:02}");
        assert!(
            listing.contains(&format!("{heading}.  {section} (")),
            "{listing}"
        );
        assert_eq!(Path::new(&stdout(w.run(&[selector]))), w.0.join(section));
    }
    let missing = w.run(&["AB0"]);
    assert!(!missing.status.success() && missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("No such sector"));
}

#[test]
fn spaced_jump_targets_keep_literal_names_and_resolve_selectors() {
    let w = Workspace::new();
    let group = w.0.join("group");
    for name in ["A 2", "alpha", "omega"] {
        fs::create_dir_all(group.join(name).join(".git")).unwrap();
    }
    save(
        &w.0.join(".hop"),
        &[routes(
            &group,
            "personal",
            false,
            &["A 1", "A 2", "alpha", "omega"],
        )],
    );
    for (target, item) in [
        ("a 3", "omega"),
        (" A3 ", "omega"),
        (" alpha ", "alpha"),
        ("A 2", "A 2"),
        ("A1", "A 2"),
    ] {
        assert_eq!(stdout(w.run(&[target])), group.join(item).to_str().unwrap());
    }
    let unavailable = w.run(&["A 1"]);
    assert!(!unavailable.status.success() && unavailable.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unavailable.stderr).contains("unavailable"));
    assert!(!w.run(&["path", " alpha "]).status.success());
}

#[test]
fn version_is_printed_on_stderr() {
    let w = Workspace::new();
    let version = ok(w.run(&["-v"]));
    assert!(version.stdout.is_empty());
    assert_eq!(
        version.stderr,
        format!("Hop v{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
}

#[test]
fn explicit_migration_reconciles_every_scope_and_preserves_input_and_history() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let routing = home.join("routing");
    fs::create_dir_all(&routing).unwrap();
    let root = w.0.join("projects");
    let excluded = root.join("backup");
    let settings = format!(
        "version=5\nscan_root={}\nexcluded=[{}]\n",
        serde_json::json!(root),
        serde_json::json!(excluded)
    );
    fs::write(home.join("config.toml"), &settings).unwrap();
    let history = "version=2\n[[projects]]\nname='repo'\npath='/old/repo'\njumps=19\n";
    fs::write(home.join("history.toml"), history).unwrap();
    let mut inputs = Vec::new();
    for scope in ["personal", "work", "archive"] {
        let group = root.join(scope);
        if scope == "personal" {
            fs::create_dir_all(group.join("repo/.git")).unwrap();
        }
        let source = routing.join(format!("{scope}.toml"));
        let contents = format!(
            "version=5\n{}",
            routes(
                &group,
                "personal",
                true,
                if scope == "personal" {
                    &["repo"]
                } else {
                    &["unavailable"]
                }
            )
        );
        fs::write(&source, &contents).unwrap();
        inputs.push((source, contents));
    }
    assert!(!w.run(&["config"]).status.success());
    let preview = ok(w.run(&["migrate"]));
    let saved = home.join("preview.toml");
    let write = || w.run(&["migrate", "--output", saved.to_str().unwrap()]);
    assert!(ok(write()).stdout.is_empty());
    assert_eq!(fs::read(&saved).unwrap(), preview.stdout);
    assert!(!write().status.success());
    assert!(
        !w.run(&[
            "migrate",
            "--output",
            home.join("config.toml").to_str().unwrap()
        ])
        .status
        .success()
    );
    assert!(String::from_utf8_lossy(&preview.stderr).contains("Preview"));
    assert_eq!(
        fs::read_to_string(home.join("config.toml")).unwrap(),
        settings
    );
    assert_eq!(
        fs::read_to_string(home.join("history.toml")).unwrap(),
        history
    );
    for (p, s) in inputs {
        assert_eq!(fs::read_to_string(p).unwrap(), s);
    }
    let parsed = hop::config::Config::parse(std::str::from_utf8(&preview.stdout).unwrap()).unwrap();
    assert_eq!(parsed.scan_root.as_ref(), Some(&root));
    assert_eq!(parsed.excluded, [excluded]);
    assert_eq!(parsed.sections.len(), 3);
    for (section, name) in parsed.sections.iter().zip(["personal", "work", "archive"]) {
        assert_eq!(section.scope.name(), name);
        assert!(section.jump_root);
        assert_eq!(section.root, root.join(name));
    }
    fs::write(home.join("config.toml"), &preview.stdout).unwrap();
    assert_eq!(
        Path::new(&stdout(w.run(&["path", "repo"]))),
        root.join("personal").join("repo")
    );
    assert!(
        String::from_utf8_lossy(&ok(w.run(&["stats"])).stderr)
            .contains("Total successful jumps: 19")
    );
    assert!(!w.run(&["migrate"]).status.success());
    fs::write(home.join("config.toml"), settings).unwrap();
    fs::remove_file(routing.join("archive.toml")).unwrap();
    assert!(w.run(&["migrate"]).status.success());
    fs::remove_file(routing.join("work.toml")).unwrap();
    let missing = w.run(&["migrate"]);
    assert!(
        !missing.status.success()
            && missing.stdout.is_empty()
            && String::from_utf8_lossy(&missing.stderr).contains("work.toml")
    );
}

#[test]
fn default_scope_and_moved_history_are_independent_of_configuration_writes() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let old = w.0.join("tools");
    let new = w.0.join("dev-tools");
    fs::create_dir_all(old.join("hop/.git")).unwrap();
    let config = save(
        &home,
        &[routes(&old, "personal", true, &["hop", "unavailable"])],
    );
    let original = fs::read(&config).unwrap();
    let scopes = String::from_utf8(ok(w.run(&["scopes"])).stderr).unwrap();
    assert_eq!(
        scopes
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["personal", "2", "1", "*"]
    );
    assert!(ok(w.run(&["--set-default-scope=work"])).stdout.is_empty());
    assert_eq!(fs::read(&config).unwrap(), original);
    assert_eq!(
        fs::read_to_string(home.join("default-scope")).unwrap(),
        "work\n"
    );
    ok(w.run(&["--record-jump", old.join("hop").to_str().unwrap()]));
    fs::rename(&old, &new).unwrap();
    save(&home, &[routes(&new, "archive", false, &["hop"])]);
    assert_eq!(stdout(w.run(&["hop"])), new.join("hop").to_str().unwrap());
    assert_eq!(
        stdout(w.run(&["--frequent", "1", "--scope", "archive"])),
        new.join("hop").to_str().unwrap()
    );
    assert_eq!(
        stdout(w.run(&["1", "--scope=archive"])),
        new.join("hop").to_str().unwrap()
    );
    ok(w.run(&["--record-jump", new.join("hop").to_str().unwrap()]));
    assert!(
        String::from_utf8_lossy(&ok(w.run(&["stats"])).stderr)
            .contains(&format!("2  hop  {}", new.join("hop").display()))
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(home.join("history.toml"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn ownership_checks_span_scopes_and_unavailable_items() {
    let w = Workspace::new();
    let p = w.0.join("personal");
    let home = w.0.join(".hop");
    for (sections, reason) in [
        (
            vec![routes(&p, "personal", false, &["same", "same"])],
            "duplicate jump destination",
        ),
        (
            vec![
                routes(&p, "personal", false, &[]),
                routes(&p, "work", false, &[]),
            ],
            "duplicate section root",
        ),
        (
            vec![
                routes(&p, "personal", false, &["owner"]),
                routes(&p.join("owner"), "archive", false, &["child"]),
            ],
            "overlap",
        ),
    ] {
        save(&home, &sections);
        let invalid = w.run(&["list", "--scope", "work"]);
        assert!(
            !invalid.status.success()
                && invalid.stdout.is_empty()
                && String::from_utf8_lossy(&invalid.stderr).contains(reason),
            "{invalid:?}"
        );
    }
    save(
        &home,
        &[routes(&p, "work", true, &["owner", "owner/child"])],
    );
    ok(w.run(&["config"]));
    #[cfg(unix)]
    {
        fs::create_dir_all(p.join("dest/.git")).unwrap();
        std::os::unix::fs::symlink(p.join("dest"), p.join("alias")).unwrap();
        save(&home, &[routes(&p, "work", false, &["dest", "alias"])]);
        assert!(!w.run(&["config"]).status.success());
    }
}

#[test]
fn home_override_precedes_markers_and_dev_falls_back_to_standalone() {
    let w = Workspace::new();
    let default = w.0.join(".hop");
    let custom = w.0.join(".toolbelt/hop");
    let binary = custom
        .join("bin")
        .join(format!("hop{}", std::env::consts::EXE_SUFFIX));
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    install_test_binary(&binary);
    // Use config (read only) to probe the dev fallback without creating either home.
    let dev = w.run(&["config"]);
    assert!(
        String::from_utf8_lossy(&dev.stderr)
            .contains(default.join("config.toml").to_str().unwrap())
    );
    assert!(!default.exists());
    fs::write(custom.join(".hop-install"), "").unwrap();
    assert_eq!(
        fs::canonicalize(stdout(w.run_binary(&binary, &["~"]))).unwrap(),
        fs::canonicalize(&custom).unwrap()
    );
    let separate = w.0.join("override");
    fs::create_dir(&separate).unwrap();
    let o = Command::new(&binary)
        .arg("~")
        .env("HOP_HOME", &separate)
        .env("HOME", &w.0)
        .env("USERPROFILE", &w.0)
        .output()
        .unwrap();
    assert_eq!(Path::new(&stdout(o)), separate);
    let without_profile = Command::new(&binary)
        .arg("~")
        .env("HOP_HOME", &separate)
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .output()
        .unwrap();
    assert_eq!(Path::new(&stdout(without_profile)), separate);
}

#[cfg(unix)]
#[test]
fn recording_uses_the_home_selected_before_changing_directory() {
    let w = Workspace::new();
    let home = w.0.join("relative-kit");
    let group = w.0.join("group");
    fs::create_dir_all(group.join("alpha/.git")).unwrap();
    save(&home, &[routes(&group, "personal", false, &["alpha"])]);
    let run = Command::new("bash")
        .args(["-c", r#"eval "$("$BINARY" --shell-init)"; hop A1"#])
        .current_dir(&w.0)
        .env("HOME", &w.0)
        .env("HOP_HOME", "relative-kit")
        .env("BINARY", env!("CARGO_BIN_EXE_hop"))
        .output()
        .unwrap();
    ok(run);
    assert!(
        fs::read_to_string(home.join("history.toml"))
            .unwrap()
            .contains("jumps = 1")
    );
    assert!(!group.join("alpha/relative-kit").exists());
}

#[test]
fn scan_classifies_ownership_and_prunes_excluded_subtrees() {
    let w = Workspace::new();
    let p = w.0.join("projects");
    for dir in ["owner/nested", "new", "excluded/hidden", "target/generated"] {
        fs::create_dir_all(p.join(dir).join(".git")).unwrap();
    }
    let home = w.0.join(".hop");
    let path = save(&home, &[routes(&p, "work", false, &["owner", "missing"])]);
    fs::create_dir_all(p.join("owner/.git")).unwrap();
    let config = fs::read_to_string(&path).unwrap().replace(
        "version = 6",
        &format!(
            "version = 6\nexcluded=[{}]",
            serde_json::json!(p.join("excluded"))
        ),
    );
    fs::write(&path, &config).unwrap();
    let o = ok(w.run(&["scan", "--root=projects"]));
    let report = String::from_utf8(o.stderr).unwrap();
    assert!(o.stdout.is_empty());
    for (label, path) in [
        ("Inside ", p.join("owner")),
        ("Candidate: ", p.join("new")),
        ("Unavailable: ", p.join("missing")),
    ] {
        assert!(
            report.contains(&format!("{label}{}", path.display())),
            "{report}"
        );
    }
    assert!(!report.contains("hidden") && !report.contains("generated"));
    assert_eq!(fs::read_to_string(path).unwrap(), config);
    for args in [
        vec!["config", "--root", "projects"],
        vec!["--root=projects"],
        vec!["list", "--json", "--all-scopes", "--scope=work"],
    ] {
        assert!(!w.run(&args).status.success());
    }
}

#[cfg(unix)]
#[test]
fn shell_integration_separates_machine_results_and_records_only_completed_jumps() {
    use std::os::unix::fs::PermissionsExt;
    let w = Workspace::new();
    let home = w.0.join("kit's space");
    let bin = home.join("bin/hop");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    install_test_binary(&bin);
    fs::write(home.join(".hop-install"), "").unwrap();
    let group = w.0.join("alpha [1]");
    let project = group.join("alpha [1]");
    let work = w.0.join("work");
    let work_project = work.join("repo");
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::create_dir_all(work_project.join(".git")).unwrap();
    let original = save(
        &home,
        &[
            routes(&group, "personal", false, &["alpha [1]"]),
            routes(&work, "work", false, &["repo"]),
        ],
    );
    let initial = fs::read(&original).unwrap();
    let bridge = ok(w.run_binary(&bin, &["--shell-init", "--install-loader"])).stdout;
    fs::write(home.join("init.zsh"), bridge).unwrap();
    let stub = home.join("bin/pbcopy");
    fs::write(&stub, "#!/bin/sh\ncat > \"$HOP_TEST_COPY\"\n").unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let script = r#"
        set -eu
        . "$KIT/init.zsh"
        . "$KIT/init.zsh"
        case ":$PATH:" in *":$KIT/bin:"*":$KIT/bin:"*) exit 12;; esac
        start=$PWD
        target=$(hop path 'alpha [1]')
        test "$PWD" = "$start"
        test "$target" = "$DEST"
        hop list --json
        test "$PWD" = "$start"
        hop list
        if hop Z999; then exit 13; fi
        test "$PWD" = "$start"
        hop --copy-path A0
        test "$(cat "$HOP_TEST_COPY")" = "$SECTION_ROOT"
        test "$PWD" = "$start"
        hop -c a1
        test "$(cat "$HOP_TEST_COPY")" = "$DEST"
        test "$PWD" = "$start"
        hop -w -c a1
        test "$(cat "$HOP_TEST_COPY")" = "$WORK_DEST"
        test "$PWD" = "$start"
        hop a1
        test "$PWD" = "$DEST"
        hop <<< a0
        test "$PWD" = "$SECTION_ROOT"
        hop '~'
        test "$PWD" = "$KIT"
    "#;
    let mut shells = vec!["bash"];
    if cfg!(target_os = "macos") {
        shells.push("zsh");
    }
    for (i, shell) in shells.into_iter().enumerate() {
        let output = Command::new(shell)
            .args(["-c", script])
            .current_dir(&w.0)
            .env_remove("HOP_HOME")
            .env("HOME", &w.0)
            .env("KIT", &home)
            .env("SECTION_ROOT", &group)
            .env("DEST", &project)
            .env("WORK_DEST", &work_project)
            .env("NO_COLOR", "1")
            .env("HOP_TEST_COPY", w.0.join("copied"))
            .output()
            .unwrap();
        let body = ok(output);
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&body.stdout).unwrap();
        assert_eq!(rows.len(), 1);
        let stats = ok(w.run_binary(&bin, &["stats"]));
        let report = String::from_utf8_lossy(&stats.stderr);
        assert!(
            report.contains(&format!("Total successful jumps: {}", 2 * (i + 1))),
            "{report}"
        );
        assert!(
            report.contains(&format!("{}  alpha [1]  {}", i + 1, project.display())),
            "{report}"
        );
    }
    // A real repo can disappear after lookup, before the bridge validates or enters it.
    let wrapper = home.join("bin/race");
    fs::write(&wrapper, "#!/bin/sh\nrc=0\n\"$REAL\" \"$@\" || rc=$?\nif [ \"$rc\" = 20 ]; then mv \"$DEST\" \"$DEST.moved\"; fi\nexit \"$rc\"\n").unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let result=Command::new("bash").args(["-c",r#"eval "$("$REAL" --shell-init)"; if hop A1; then exit 14; fi; test "$PWD" = "$START""#]).current_dir(&w.0)
        .env("HOME",&w.0).env("HOP_HOME",&home).env("HOP_SHELL_BINARY",&wrapper).env("REAL",&bin).env("DEST",&project).env("START",&w.0).output().unwrap();
    let history = fs::read_to_string(home.join("history.toml")).unwrap();
    assert!(
        result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(
        fs::read_to_string(home.join("logs/events.jsonl"))
            .unwrap()
            .contains("shell_cd_failed")
    );
    assert!(history.contains(if cfg!(target_os = "macos") {
        "jumps = 2"
    } else {
        "jumps = 1"
    }));
    assert_eq!(fs::read(original).unwrap(), initial);
}

#[cfg(unix)]
#[test]
fn release_update_uses_the_matching_asset_and_keeps_a_working_install_on_failure() {
    use std::os::unix::fs::PermissionsExt;
    let w = Workspace::new();
    let home = w.0.join(".toolbelt/hop");
    let bin = home.join("bin/hop");
    let config = save(&home, &[]);
    let config_bytes = fs::read(&config).unwrap();
    let binary = Path::new(env!("CARGO_BIN_EXE_hop"));
    let archive = w.0.join("release.tar.gz");
    ok(Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(binary.parent().unwrap())
        .arg("hop")
        .output()
        .unwrap());
    ok(Command::new("sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/install.sh"))
        .args(["--no-profile", "--archive"])
        .arg(&archive)
        .current_dir(&w.0)
        .env("HOME", &w.0)
        .env_remove("HOP_INSTALL_DIR")
        .env_remove("GH_INSTALLER_TOKEN")
        .env_remove("HOP_REPO")
        .env_remove("HOP_REF")
        .output()
        .unwrap());
    assert!(bin.is_file());
    assert!(!w.0.join(".hop").exists());
    assert_eq!(fs::read(&config).unwrap(), config_bytes);
    let fake = w.0.join("curl");
    fs::write(
        &fake,
        r#"#!/bin/sh
set -eu
dest=
api=0
for arg in "$@"; do
    case "$arg" in *fixtureToken*) exit 65;; esac
    if [ "$arg" = "-K" ] || [ "$arg" = "--config" ]; then api=1; fi
done
while [ "$#" -gt 0 ]; do
    case "$1" in -o) dest=$2; shift 2;; *) url=$1; shift;; esac
done
if [ "$api" = 1 ]; then
    read -r header
    case "$header" in *fixtureToken*) :;; *) exit 66;; esac
fi
printf '%s\n' "$url" >> "$REQUESTS"
case "$url" in
    */releases/latest) printf '{"assets":[{"id":42,"name":"%s"}]}' "$ASSET" > "$dest";;
    */releases/assets/42|*/latest/download/*) cp "$ARCHIVE" "$dest";;
    *) exit 67;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let os = std::env::consts::OS;
    let arch = if std::env::consts::ARCH == "arm" {
        "armv7"
    } else {
        std::env::consts::ARCH
    };
    let asset = format!("hop-{os}-{arch}.tar.gz");
    let requests = w.0.join("requests");
    let update = || {
        Command::new(&bin)
            .arg("update")
            .current_dir(&w.0)
            .env_remove("HOP_HOME")
            .env("HOME", &w.0)
            .env("PATH", format!("{}:/usr/bin:/bin", w.0.display()))
            .env("ARCHIVE", &archive)
            .env("ASSET", &asset)
            .env("REQUESTS", &requests)
            .output()
            .unwrap()
    };
    ok(update());
    assert!(
        fs::read_to_string(&requests)
            .unwrap()
            .ends_with(&format!("/{asset}\n"))
    );
    fs::write(
        home.join(".hop-install"),
        "repository = 'example/private-hop'",
    )
    .unwrap();
    let token = home.join("gh-token");
    fs::write(&token, "fixtureToken").unwrap();
    fs::set_permissions(&token, fs::Permissions::from_mode(0o600)).unwrap();
    ok(update());
    assert!(
        fs::read_to_string(&requests)
            .unwrap()
            .ends_with("https://api.github.com/repos/example/private-hop/releases/assets/42\n")
    );
    let loader = fs::read(home.join("init.zsh")).unwrap();
    fs::write(&archive, "bad archive").unwrap();
    assert!(!update().status.success());
    ok(w.run_binary(&bin, &["config"]));
    assert_eq!(fs::read(home.join("init.zsh")).unwrap(), loader);
    assert_eq!(fs::read(config).unwrap(), config_bytes);
}
