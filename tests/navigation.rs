use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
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

    fn run_with_input(&self, args: &[&str], input: &str) -> std::process::Output {
        let mut child = self
            .command(Path::new(env!("CARGO_BIN_EXE_hop")))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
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
    let items = serde_json::json!(items).to_string();
    format!("{}jump_root={jump_root}\n", section(root, scope, &items))
}

fn section(root: &Path, scope: &str, items: &str) -> String {
    format!(
        "[[sections]]\nscope={}\nroot={}\nitems={items}\n",
        serde_json::json!(scope),
        serde_json::json!(root)
    )
}

fn save(home: &Path, sections: &[String]) -> PathBuf {
    fs::create_dir_all(home).unwrap();
    let config = home.join("config.toml");
    fs::write(&config, format!("version = 6\n{}", sections.join("\n"))).unwrap();
    config
}

#[test]
fn single_registry_drives_jumps_literal_lookup_and_domain_json() {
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
    assert_eq!(stdout(w.run(&["p", "a1"])), p.join("12").to_str().unwrap());
    assert_eq!(stdout(w.run(&["w/a0"])), work.to_str().unwrap());
    assert_eq!(
        stdout(w.run(&["RePo-2"])),
        p.join("repo-2").to_str().unwrap()
    );
    // Without a domain prefix, code-shaped and numeric words are plain names.
    for name in ["A1", "12"] {
        assert_eq!(stdout(w.run(&[name])), p.join(name).to_str().unwrap());
    }
    // A slash keeps its name meaning unless a domain precedes a group code.
    assert_eq!(
        stdout(w.run(&["web/api"])),
        p.join("web/api").to_str().unwrap()
    );
    assert_eq!(
        stdout(w.run(&["work/api"])),
        work.join("api").to_str().unwrap()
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
    let verbose = ok(w.run(&["list", "--all-scopes", "--json", "-v"]));
    assert_eq!(verbose.stdout, json.stdout);
    let diagnostics = String::from_utf8_lossy(&verbose.stderr);
    assert!(diagnostics.contains(&format!("Hop home: {}", home.display())));
    assert!(diagnostics.contains("Registry: 8 of 9 destinations available"));
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(entries.len(), 9);
    assert_eq!(
        entries.iter().find(|e| e["name"] == "offline").unwrap()["available"],
        false
    );
    assert!(entries.iter().all(|e| e.as_object().unwrap().len() == 5));
    for domain in ["work", "w", "W"] {
        assert_eq!(
            serde_json::from_str::<Vec<serde_json::Value>>(&stdout(
                w.run(&["list", domain, "--json"])
            ))
            .unwrap()
            .len(),
            2
        );
    }
    // A JSON list without a domain covers the full registry.
    assert_eq!(stdout(w.run(&["list", "--json"])), stdout(json));
    let list = ok(w.run(&["list"]));
    assert!(list.stdout.is_empty());
    let ui = String::from_utf8(list.stderr).unwrap();
    assert!(ui.find("repo-2").unwrap() < ui.find("repo-10").unwrap());
    assert!(!ui.contains("offline"));
    // A human list without a domain shows each domain that has destinations.
    assert!(ui.find("Projects (personal)").unwrap() < ui.find("Projects (work)").unwrap());
    assert!(!ui.contains("personal-archive"), "{ui}");
    assert_eq!(fs::read(config).unwrap(), original);
    assert!(!home.join("history.toml").exists());
}

#[test]
fn direct_selectors_and_lists_partition_items_into_four_domains() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let personal = w.0.join("personal");
    let work = personal.join("work");
    let legacy = w.0.join("legacy");
    let mixed = r#"["repo", {path = "retired", is_archived = true}]"#;
    for root in [&personal, &work] {
        fs::create_dir_all(root.join("repo/.git")).unwrap();
        fs::create_dir_all(root.join("retired/.git")).unwrap();
    }
    let legacy_repo = legacy.join("legacy-repo");
    fs::create_dir_all(legacy_repo.join(".git")).unwrap();
    let config = save(
        &home,
        &[
            routes(&legacy, "archive", true, &["legacy-repo"]),
            section(&personal, "personal", mixed),
            section(&work, "work", mixed),
        ],
    );
    let original = fs::read(&config).unwrap();

    for (alias, domain, root, item, scope) in [
        ("p", "personal", &personal, "repo", "personal"),
        ("w", "work", &work, "repo", "work"),
        ("pa", "personal-archive", &personal, "retired", "archive"),
        ("wa", "work-archive", &work, "retired", "archive"),
    ] {
        // Three words, a slash, a full domain name, and mixed case all select the same root.
        for args in [
            vec![alias, "a0"],
            vec![domain, "A0"],
            vec![&*format!("{alias}/a0")],
            vec![&*format!("{}/A0", alias.to_uppercase())],
            vec![&*format!("{domain}/a0")],
            vec![alias, " a 0 "],
        ] {
            assert_eq!(Path::new(&stdout(w.run(&args))), root, "{args:?}");
        }
        let expected = root.join(item);
        assert_eq!(Path::new(&stdout(w.run(&[alias, "A1"]))), expected);
        assert_eq!(
            Path::new(&stdout(w.run(&[&format!("{alias}/A1")]))),
            expected
        );
        for opener in [alias, domain] {
            let selection = ok(w.run_with_input(&[opener], "A1\n"));
            let menu = String::from_utf8_lossy(&selection.stderr);
            assert!(menu.contains(&format!("Projects ({domain})")), "{menu}");
            assert!(!menu.contains("choose domain"), "{menu}");
            assert_eq!(Path::new(&stdout(selection)), expected);
        }
        let list = stdout(w.run(&["list", domain, "--json"]));
        assert_eq!(list, stdout(w.run(&["list", alias, "--json"])));
        let rows: Vec<serde_json::Value> = serde_json::from_str(&list).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], serde_json::json!(expected));
        assert_eq!(rows[0]["scope"], scope);
    }
    for (args, message) in [
        (
            &["2a1"][..],
            "Domain numbers were replaced by letters. Use `hop w a1`",
        ),
        (&["4A1"], "`hop wa a1` or `hop wa/a1`"),
        (&["a1"], "Add a domain before a1"),
        (&["2", "a1"], "Unknown domain \"2\". Use p, w, pa, wa"),
        (&["x", "a1"], "Unknown domain \"x\""),
        (&["5"], "Unknown destination: 5"),
        (&["w", "1"], "Expected a group code such as a1 after w"),
        (&["w", "z1"], "No such sector"),
        (&["~", "a1"], "Unknown domain \"~\""),
    ] {
        let invalid = w.run(args);
        assert!(
            !invalid.status.success() && invalid.stdout.is_empty(),
            "{args:?}"
        );
        let stderr = String::from_utf8_lossy(&invalid.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
    assert!(!w.run(&["w", "a", "1"]).status.success());
    for (input, expected) in [
        ("w\na1\n", "repo"),
        ("Work\na1\n", "repo"),
        ("2\nw\na1\n", "repo"),
    ] {
        let selection = ok(w.run_with_input(&[], input));
        let menu = String::from_utf8_lossy(&selection.stderr);
        assert!(menu.contains("choose domain <p|w|pa|wa>"), "{menu}");
        assert_eq!(
            Path::new(&stdout(selection)),
            work.join(expected),
            "{input:?}"
        );
    }
    assert_eq!(
        Path::new(&stdout(w.run(&["path", "legacy-repo"]))),
        legacy_repo
    );
    let all = stdout(w.run(&["list", "--all-scopes", "--json"]));
    assert_eq!(all, stdout(w.run(&["list", "--all-domains", "--json"])));
    assert_eq!(all, stdout(w.run(&["list", "--json"])));
    let rows: Vec<serde_json::Value> = serde_json::from_str(&all).unwrap();
    assert_eq!(rows.len(), 6);
    let legacy_row = rows
        .iter()
        .find(|row| row["name"] == "legacy-repo")
        .unwrap();
    assert_eq!(legacy_row["scope"], "archive");
    assert!(rows.iter().all(|row| row.as_object().unwrap().len() == 5));
    assert_eq!(fs::read(config).unwrap(), original);
    assert!(!home.join("default-scope").exists());
    assert!(!home.join("history.toml").exists());
}

#[test]
fn favourites_keep_group_codes_and_rank_only_marked_destinations() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let personal = w.0.join("personal");
    let work = w.0.join("work");
    for path in [
        personal.join("ordinary"),
        personal.join("special"),
        work.join("alpha"),
        work.join("marked"),
        work.join("retired"),
    ] {
        fs::create_dir_all(path.join(".git")).unwrap();
    }
    save(
        &home,
        &[
            section(
                &personal,
                "personal",
                r#"["ordinary", {path = "special", is_starred = true}]"#,
            ),
            format!(
                "{}jump_root = true\nis_archived = true\nis_starred = true\n",
                section(
                    &work,
                    "work",
                    r#"[
                        "alpha",
                        {path = "marked", is_starred = true},
                        {path = "offline", is_starred = true},
                        {path = "retired", is_archived = true, is_starred = true},
                    ]"#,
                )
            ),
        ],
    );
    let history = [
        ("alpha", work.join("alpha"), 12),
        ("marked", work.join("marked"), 1),
        ("retired", work.join("retired"), 3),
    ]
    .map(|(name, path, jumps)| {
        format!(
            "[[projects]]\nname='{name}'\npath={}\njumps={jumps}\n",
            serde_json::json!(path)
        )
    });
    fs::write(
        home.join("history.toml"),
        format!("version=2\n{}", history.join("")),
    )
    .unwrap();

    let selection = ok(w.run_with_input(&["-s"], "2A2\na2\nw/A2\n"));
    let menu = String::from_utf8_lossy(&selection.stderr);
    for code in ["p/A2", "w/A2", "wa/A0", "wa/A1"] {
        assert!(menu.contains(code), "Missing {code} in {menu}");
    }
    for name in ["ordinary", "alpha", "offline"] {
        assert!(!menu.contains(name), "Unexpected {name} in {menu}");
    }
    assert!(menu.contains("<domain>/<sector><position>"), "{menu}");
    assert_eq!(
        menu.matches("Expected a favourite code with its domain")
            .count(),
        2,
        "{menu}"
    );
    assert_eq!(Path::new(&stdout(selection)), work.join("marked"));
    assert_eq!(
        Path::new(&stdout(w.run_with_input(&["-s"], "wa a0\n"))),
        work
    );
    let selection = ok(w.run_with_input(&["-s", "w"], "wa/A0\na2\n"));
    let menu = String::from_utf8_lossy(&selection.stderr);
    assert!(menu.contains("Favourite projects (work)"), "{menu}");
    assert!(
        menu.contains("Choose a favourite from this domain"),
        "{menu}"
    );
    assert_eq!(Path::new(&stdout(selection)), work.join("marked"));
    assert_eq!(
        Path::new(&stdout(w.run_with_input(&["-s", "work"], "w a2\n"))),
        work.join("marked")
    );
    for args in [&["--favourites", "w", "a2"][..], &["-s", "w/a2"]] {
        assert_eq!(Path::new(&stdout(w.run(args))), work.join("marked"));
    }
    assert_eq!(Path::new(&stdout(w.run(&["-s", "wa/a0"]))), work);
    for args in [&["-s", "w/A1"][..], &["-s", "w", "a1"], &["-s", "alpha"]] {
        let unmarked = w.run(args);
        assert!(
            !unmarked.status.success() && unmarked.stdout.is_empty(),
            "{unmarked:?}"
        );
    }
    assert_eq!(
        Path::new(&stdout(w.run(&["-fs", "1"]))),
        work.join("retired")
    );
    let verbose = ok(w.run(&["-fsv", "1"]));
    let target = work.join("retired");
    assert!(
        String::from_utf8_lossy(&verbose.stderr)
            .contains(&format!("Selected: {}", target.display()))
    );
    assert_eq!(Path::new(&stdout(verbose)), target);
    assert_eq!(
        Path::new(&stdout(w.run_with_input(&["-fs"], "2\n"))),
        work.join("marked")
    );
    assert_eq!(
        Path::new(&stdout(w.run_with_input(&["--frequent"], "w\n1\n"))),
        work.join("alpha")
    );
    // Positions rank across domains unless a domain precedes them.
    assert_eq!(Path::new(&stdout(w.run(&["-f", "1"]))), work.join("alpha"));
    assert_eq!(
        Path::new(&stdout(w.run(&["-f", "2"]))),
        work.join("retired")
    );
    for args in [&["-f", "w", "2"][..], &["-f", "w/2"], &["-f", "work", "2"]] {
        assert_eq!(
            Path::new(&stdout(w.run(args))),
            work.join("marked"),
            "{args:?}"
        );
    }
    assert_eq!(
        Path::new(&stdout(w.run(&["-f", "wa", "1"]))),
        work.join("retired")
    );
    assert_eq!(
        Path::new(&stdout(w.run(&["-fs", "w", "1"]))),
        work.join("marked")
    );
    assert_eq!(
        Path::new(&stdout(w.run_with_input(&["-f", "w"], "1\n"))),
        work.join("alpha")
    );
    // A group code still works with -f once a domain is named.
    assert_eq!(
        Path::new(&stdout(w.run(&["-f", "w", "a2"]))),
        work.join("marked")
    );
    let frequent = String::from_utf8(ok(w.run(&["list", "-f"])).stderr).unwrap();
    // Without a domain the ranked list spans every domain.
    assert!(frequent.contains("- Frequent projects -"), "{frequent}");
    for (higher, lower) in [
        ("alpha", "retired"),
        ("retired", "marked"),
        ("marked", "special"),
    ] {
        assert!(
            frequent.find(higher).unwrap() < frequent.find(lower).unwrap(),
            "{frequent}"
        );
    }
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
        let expected = w.0.join(section);
        assert_eq!(Path::new(&stdout(w.run(&["p", selector]))), expected);
        assert_eq!(
            Path::new(&stdout(w.run(&[&format!("p/{heading}0")]))),
            expected
        );
    }
    let missing = w.run(&["p", "AB0"]);
    assert!(!missing.status.success() && missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("No such sector"));
}

#[test]
fn spaced_jump_targets_keep_literal_names_and_resolve_selectors() {
    let w = Workspace::new();
    let group = w.0.join("group");
    for name in ["1A3", "3d-tools", "A 2", "alpha", "omega"] {
        fs::create_dir_all(group.join(name).join(".git")).unwrap();
    }
    save(
        &w.0.join(".hop"),
        &[routes(
            &group,
            "personal",
            false,
            &["1A3", "3d-tools", "A 1", "A 2", "alpha", "omega"],
        )],
    );
    for (args, item) in [
        (&["p", "a 5"][..], "omega"),
        (&["p", " A5 "], "omega"),
        (&["p a 5"], "omega"),
        (&[" p/A5 "], "omega"),
        (&[" alpha "], "alpha"),
        (&["A 2"], "A 2"),
        (&["p", "A1"], "1A3"),
        (&["1a3"], "1A3"),
        (&["p", "a3"], "A 2"),
        (&["3d-tools"], "3d-tools"),
    ] {
        assert_eq!(
            stdout(w.run(args)),
            group.join(item).to_str().unwrap(),
            "{args:?}"
        );
    }
    let unavailable = w.run(&["A 1"]);
    assert!(!unavailable.status.success() && unavailable.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unavailable.stderr).contains("unavailable"));
    assert!(!w.run(&["path", " alpha "]).status.success());
    assert_eq!(
        Path::new(&stdout(w.run(&["path", "1A3"]))),
        group.join("1A3")
    );
}

#[test]
fn version_is_printed_on_stderr() {
    let w = Workspace::new();
    for flag in ["-V", "--version"] {
        let version = ok(w.run(&[flag]));
        assert!(version.stdout.is_empty());
        assert_eq!(
            version.stderr,
            format!("Hop v{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
        );
    }
}

#[test]
fn init_creates_an_example_once_and_preserves_existing_config_bytes() {
    let w = Workspace::new();
    let (first, second) = std::thread::scope(|scope| {
        let other_init = scope.spawn(|| w.run(&["init"]));
        (w.run(&["init"]), other_init.join().unwrap())
    });
    let created = [first, second]
        .into_iter()
        .map(ok)
        .filter(|output| String::from_utf8_lossy(&output.stderr).contains("Created example config"))
        .count();
    assert_eq!(created, 1);

    let config = w.0.join(".hop/config.toml");
    let example = fs::read_to_string(&config).unwrap();
    assert!(example.contains("# [[sections]]") && example.contains("is_starred = true"));
    assert_eq!(stdout(w.run(&["list", "--all-domains", "--json"])), "[]");

    for existing in ["version = 6\r\n# My registry\r\n", "", "unfinished = ["] {
        fs::write(&config, existing).unwrap();
        let output = ok(w.run(&["init"]));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Config already exists"));
        assert_eq!(fs::read(&config).unwrap(), existing.as_bytes());
    }
}

#[test]
fn explicit_migration_reconciles_every_scope_and_preserves_input_and_history() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let routing = home.join("routing");
    fs::create_dir_all(&routing).unwrap();
    let init = w.run(&["init"]);
    assert!(!init.status.success());
    assert!(String::from_utf8_lossy(&init.stderr).contains("hop migrate"));
    assert!(!home.join("config.toml").exists());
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
fn domains_table_and_moved_history_are_independent_of_configuration_writes() {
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
    let domains = String::from_utf8(ok(w.run(&["domains"])).stderr).unwrap();
    assert!(
        domains.contains("KEY") && domains.contains("PROJECTS") && domains.contains("AVAILABLE")
    );
    assert!(!domains.contains("DEFAULT"), "{domains}");
    let row = |key: &str| {
        domains
            .lines()
            .find(|line| line.split_whitespace().next() == Some(key))
            .unwrap()
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(row("p"), ["p", "personal", "2", "1"]);
    assert_eq!(row("wa"), ["wa", "work-archive", "0", "0"]);
    // The retired default-domain option is gone and leaves no state behind.
    let retired = w.run(&["--set-default-domain", "work"]);
    assert!(!retired.status.success() && retired.stdout.is_empty());
    assert!(!home.join("default-scope").exists());
    assert_eq!(fs::read(&config).unwrap(), original);
    ok(w.run(&["--record-jump", old.join("hop").to_str().unwrap()]));
    fs::rename(&old, &new).unwrap();
    save(
        &home,
        &[section(
            &new,
            "personal",
            r#"[{path = "hop", is_archived = true}]"#,
        )],
    );
    // A stale default from an older release is ignored.
    fs::write(home.join("default-scope"), "archive\n").unwrap();
    assert_eq!(stdout(w.run(&["hop"])), new.join("hop").to_str().unwrap());
    assert_eq!(
        stdout(w.run(&["--frequent", "1"])),
        new.join("hop").to_str().unwrap()
    );
    assert_eq!(
        stdout(w.run(&["-f", "pa", "1"])),
        new.join("hop").to_str().unwrap()
    );
    let empty_domain = w.run(&["p"]);
    assert!(!empty_domain.status.success() && empty_domain.stdout.is_empty());
    assert!(String::from_utf8_lossy(&empty_domain.stderr).contains("No available destinations"));
    let bare = w.run(&["A1"]);
    assert!(!bare.status.success() && bare.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bare.stderr).contains("Add a domain before a1"));
    assert_eq!(stdout(w.run(&["pa/A1"])), new.join("hop").to_str().unwrap());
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
fn configured_domain_aliases_replace_the_defaults_everywhere() {
    let w = Workspace::new();
    let home = w.0.join(".hop");
    let personal = w.0.join("mine");
    let work = w.0.join("company");
    for path in [personal.join("notes"), work.join("api")] {
        fs::create_dir_all(path.join(".git")).unwrap();
    }
    let config = save(
        &home,
        &[
            "[domains]\npersonal = \"me\"\nwork = \"job\"\n".to_owned(),
            section(&personal, "personal", r#"["notes"]"#),
            section(&work, "work", r#"[{path = "api", is_starred = true}]"#),
        ],
    );
    let original = fs::read(&config).unwrap();
    for args in [
        &["job", "a1"][..],
        &["job/a1"],
        &["JOB", "A1"],
        &["work", "a1"],
        &["-s", "job", "a1"],
    ] {
        assert_eq!(
            Path::new(&stdout(w.run(args))),
            work.join("api"),
            "{args:?}"
        );
    }
    assert_eq!(
        Path::new(&stdout(w.run(&["me", "a1"]))),
        personal.join("notes")
    );
    // An omitted alias keeps its default; a replaced alias stops working.
    let replaced = w.run(&["w", "a1"]);
    assert!(!replaced.status.success() && replaced.stdout.is_empty());
    let message = String::from_utf8_lossy(&replaced.stderr);
    assert!(message.contains("Use me, job, pa, wa"), "{message}");
    let hint = String::from_utf8_lossy(&w.run(&["2a1"]).stderr).into_owned();
    assert!(hint.contains("`hop job a1`"), "{hint}");
    let domains = String::from_utf8(ok(w.run(&["domains"])).stderr).unwrap();
    assert!(
        domains.contains("  job ") && domains.contains("  pa "),
        "{domains}"
    );
    let favourites = String::from_utf8(ok(w.run(&["list", "-s"])).stderr).unwrap();
    assert!(favourites.contains("job/A1"), "{favourites}");
    let selection = ok(w.run_with_input(&[], "job\na1\n"));
    assert!(String::from_utf8_lossy(&selection.stderr).contains("<me|job|pa|wa>"));
    assert_eq!(Path::new(&stdout(selection)), work.join("api"));
    assert_eq!(
        stdout(w.run(&["list", "job", "--json"])),
        stdout(w.run(&["list", "work", "--json"]))
    );
    assert_eq!(fs::read(&config).unwrap(), original);

    save(&home, &["[domains]\nwork = \"p\"\n".to_owned()]);
    for args in [&["config"][..], &["list"], &["p"]] {
        let invalid = w.run(args);
        assert!(
            !invalid.status.success() && invalid.stdout.is_empty(),
            "{args:?}"
        );
        assert!(
            String::from_utf8_lossy(&invalid.stderr)
                .contains("Domains personal and work share the alias"),
            "{invalid:?}"
        );
    }
}

#[test]
fn ownership_checks_span_domains_and_unavailable_items() {
    let w = Workspace::new();
    let p = w.0.join("personal");
    let home = w.0.join(".hop");
    for (sections, reason) in [
        (
            vec![section(
                &p,
                "personal",
                r#"["same", {path = "same", is_archived = true}]"#,
            )],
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
        let invalid = w.run(&["list", "work"]);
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
        .args(["-c", r#"eval "$("$BINARY" --shell-init)"; hop p A1"#])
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
        vec!["list", "work", "--json", "--all-scopes"],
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
            section(&work, "work", r#"[{path = "repo", is_starred = true}]"#),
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
        if hop p Z999; then exit 13; fi
        test "$PWD" = "$start"
        if hop a1; then exit 15; fi
        test "$PWD" = "$start"
        hop --copy-path p/A0
        test "$(cat "$HOP_TEST_COPY")" = "$SECTION_ROOT"
        test "$PWD" = "$start"
        hop -c p a1
        test "$(cat "$HOP_TEST_COPY")" = "$DEST"
        test "$PWD" = "$start"
        hop -fsc 1
        test "$(cat "$HOP_TEST_COPY")" = "$WORK_DEST"
        test "$PWD" = "$start"
        hop -c w/a1
        test "$(cat "$HOP_TEST_COPY")" = "$WORK_DEST"
        test "$PWD" = "$start"
        hop p a1
        test "$PWD" = "$DEST"
        hop <<< $'p\na0'
        test "$PWD" = "$SECTION_ROOT"
        hop w/a1
        test "$PWD" = "$WORK_DEST"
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
        assert_eq!(rows.len(), 2);
        let stats = ok(w.run_binary(&bin, &["stats"]));
        let report = String::from_utf8_lossy(&stats.stderr);
        assert!(
            report.contains(&format!("Total successful jumps: {}", 3 * (i + 1))),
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
    let result=Command::new("bash").args(["-c",r#"eval "$("$REAL" --shell-init)"; if hop p A1; then exit 14; fi; test "$PWD" = "$START""#]).current_dir(&w.0)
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
    use sha2::{Digest, Sha256};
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
    */releases/latest)
        printf '{"tag_name":"%s","prerelease":false,"assets":[{"id":42,"name":"%s","digest":"sha256:%s"}]}' \
            "$RELEASE_TAG" "$ASSET" "$DIGEST" > "$dest";;
    */releases/assets/42|*/releases/download/*) cp "$ARCHIVE" "$dest";;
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
    let tag = concat!("v", env!("CARGO_PKG_VERSION"));
    let digest = format!("{:x}", Sha256::digest(fs::read(&archive).unwrap()));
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
            .env("RELEASE_TAG", tag)
            .env("DIGEST", &digest)
            .env("REQUESTS", &requests)
            .output()
            .unwrap()
    };
    ok(update());
    assert!(
        fs::read_to_string(&requests)
            .unwrap()
            .ends_with(&format!("/releases/download/{tag}/{asset}\n"))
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
    let installed = fs::read(&bin).unwrap();
    fs::write(&archive, "bad archive").unwrap();
    let failed = update();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("SHA-256 mismatch"));
    ok(w.run_binary(&bin, &["config"]));
    assert_eq!(fs::read(bin).unwrap(), installed);
    assert_eq!(fs::read(home.join("init.zsh")).unwrap(), loader);
    assert_eq!(fs::read(config).unwrap(), config_bytes);
}
