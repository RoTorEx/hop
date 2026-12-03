use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use crate::cli::{Action, Cli};
use crate::config::{self, Config};
use crate::history;
use crate::home::Home;
use crate::registry::{self, Entry, Registry, Scope};
use crate::{scan, shell, ui, update, usage};
use serde_json::json;

pub fn run(args: Cli) -> Result<u8, String> {
    let scope_override = args.validate()?;
    if args.shell_init {
        let path = match std::env::var_os("HOP_SHELL_BINARY").filter(|p| !p.is_empty()) {
            Some(binary) => PathBuf::from(binary),
            None => std::env::current_exe().map_err(|e| format!("Cannot locate Hop: {e}"))?,
        };
        if !path.is_absolute() {
            return Err("Shell integration requires an absolute executable path".into());
        }
        if args.install_loader {
            print!("{}", shell::loader(&path));
        } else {
            println!("{}", shell::init(&path));
        }
        return Ok(0);
    }
    let home = Home::current(args.record_from.as_deref())?;
    if let Some(scope) = args.set_default_scope {
        home.set_default_scope(scope).map_err(|e| e.to_string())?;
        eprintln!("Default scope: {}", scope.name());
        return Ok(0);
    }
    usage::init("hop", home.directory.join("logs/events.jsonl"));
    if args.record_jump_failed {
        usage::event(
            "project_jump",
            "error",
            json!({"error_code":"shell_cd_failed"}),
        );
        return Ok(0);
    }
    if let Some(path) = &args.record_jump {
        record(&home, path)?;
        return Ok(0);
    }
    let registry = || Config::load(&home.directory).map(|config| Registry::new(&config));
    match &args.command {
        Some(Action::Migrate { output }) => {
            let preview = config::migrate(&home.directory)?;
            if let Some(path) = output {
                let path = std::path::absolute(path).map_err(|e| e.to_string())?;
                let mut file = tempfile::NamedTempFile::new_in(
                    path.parent().ok_or("Missing output directory")?,
                )
                .map_err(|e| e.to_string())?;
                file.write_all(preview.as_bytes())
                    .and_then(|_| file.as_file().sync_all())
                    .map_err(|e| e.to_string())?;
                file.persist_noclobber(&path)
                    .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
                eprintln!("Review the migration preview in {}", path.display());
            } else {
                eprintln!(
                    "Preview for {}. Use --output <new-file> to save it for review.",
                    home.directory.join("config.toml").display()
                );
                print!("{preview}");
            }
        }
        Some(Action::Update) => update::run(&home)?,
        Some(Action::Scan { root }) => {
            let config = Config::optional(&home.directory)?;
            scan::run(home.user.as_deref(), config.as_ref(), root.as_deref())?;
        }
        Some(Action::Config) => {
            Config::load(&home.directory)?;
            eprintln!("{}", home.directory.join("config.toml").display());
        }
        Some(Action::Stats) => stats(&home)?,
        None if args
            .target
            .as_deref()
            .is_some_and(|t| t == "~" || Some(Path::new(t)) == home.user.as_deref()) =>
        {
            return emit(&home.directory, &args);
        }
        Some(Action::Path { name }) => println!("{}", registry()?.lookup(name)?.display()),
        Some(Action::Scopes) => scopes(&registry()?, home.default_scope()?),
        Some(Action::List {
            json: true,
            all_scopes,
        }) => {
            let scope = if *all_scopes {
                None
            } else {
                Some(active_scope(&home, scope_override)?)
            };
            let registry = registry()?;
            let entries: Vec<_> = registry.in_scope(scope).collect();
            let mut out = io::stdout().lock();
            serde_json::to_writer(&mut out, &entries).map_err(|e| e.to_string())?;
            writeln!(out).map_err(|e| e.to_string())?;
        }
        None | Some(Action::List { json: false, .. }) => {
            return navigate(&home, &registry()?, &args, scope_override);
        }
    }
    Ok(0)
}

fn scopes(registry: &Registry, default: Scope) {
    eprintln!(
        "{:<8} {:>8} {:>9}  DEFAULT",
        "SCOPE", "PROJECTS", "AVAILABLE"
    );
    for scope in Scope::ALL {
        let items = registry.in_scope(Some(scope)).filter(|e| !e.jump_root);
        let (mut count, mut available) = (0, 0);
        for entry in items {
            count += 1;
            available += usize::from(entry.available);
        }
        let marker = if scope == default { "*" } else { "" };
        eprintln!(
            "{:<8} {:>8} {:>9}  {marker}",
            scope.name(),
            count,
            available
        );
    }
}

fn record(home: &Home, path: &Path) -> Result<(), String> {
    if path != home.directory && path.is_dir() {
        let config = Config::optional(&home.directory)?;
        let section_root = config
            .as_ref()
            .is_some_and(|config| config.sections.iter().any(|section| section.root == path));
        if section_root || path.join(".git").exists() {
            let names = config
                .as_ref()
                .map(Registry::new)
                .map(|registry| registry.names)
                .unwrap_or_default();
            history::record(&home.directory, &names, path)
                .map_err(|e| format!("Cannot update jump history: {e}"))?;
            usage::event(
                "project_jump",
                "success",
                json!({"stage":"shell_cd_completed"}),
            );
        }
    }
    Ok(())
}

fn stats(home: &Home) -> Result<(), String> {
    let names = Config::optional(&home.directory)?
        .as_ref()
        .map(Registry::new)
        .map(|r| r.names)
        .unwrap_or_default();
    let counts = history::load(&home.directory, &names).map_err(|e| e.to_string())?;
    let total: u128 = counts.values().map(|c| u128::from(c.jumps)).sum();
    eprintln!("Total successful jumps: {total}");
    let mut rows: Vec<_> = counts.values().collect();
    rows.sort_by_key(|e| std::cmp::Reverse(e.jumps));
    for row in rows {
        eprintln!("  {}  {}  {}", row.jumps, row.name, row.path.display());
    }
    eprintln!("Interactive search time (retained events, up to 90 days):");
    let summary = usage::search_summary().map_err(|e| e.to_string())?;
    if summary.is_empty() {
        eprintln!("  No recorded searches");
    }
    for ((mode, result), (count, ms)) in summary {
        eprintln!(
            "  {mode}, {result}: {count} searches, {:.2} s average",
            ms as f64 / count as f64 / 1000.0
        );
    }
    Ok(())
}

fn active_scope(home: &Home, scope: Option<Scope>) -> Result<Scope, String> {
    scope.map_or_else(|| home.default_scope(), Ok)
}

fn navigate(
    home: &Home,
    registry: &Registry,
    args: &Cli,
    scope_override: Option<Scope>,
) -> Result<u8, String> {
    // Compact selectors are reserved. A spaced argument can be a registered name.
    let name_candidate = |input: &str| {
        !position_shaped(input)
            && (input.contains(char::is_whitespace) || !registry::selector_shaped(input))
    };
    if let Some(raw) = args.target.as_deref().filter(|s| name_candidate(s)) {
        if let Some(path) = registry.find(raw)? {
            return emit(path, args);
        }
        let trimmed = raw.trim();
        if raw != trimmed && name_candidate(trimmed) {
            if let Some(path) = registry.find(trimmed)? {
                return emit(path, args);
            }
        }
        if !position_shaped(trimmed) && !registry::selector_shaped(trimmed) {
            return Err(format!("Unknown destination: {raw}"));
        }
    }
    let target = args.target.as_deref().map(str::trim);
    let numeric = target.is_some_and(position_shaped);
    let scope = active_scope(home, scope_override)?;
    let color = !args.no_color && ui::color_enabled();
    let list = args.command.is_some();
    let selected = if args.frequent || numeric {
        let history = history::load(&home.directory, &registry.names).map_err(|e| e.to_string())?;
        let rows = history::ranked(registry, scope, &history);
        if let Some(t) = target {
            Some(position(&rows, t)?)
        } else {
            ui::render_frequent(
                &mut io::stderr().lock(),
                &rows,
                scope,
                home.user.as_deref(),
                color,
            )
            .map_err(|e| e.to_string())?;
            if list {
                return Ok(0);
            }
            if rows.is_empty() {
                return Err(format!("No available {} destinations", scope.name()));
            }
            ui::prompt(true, args.copy_path, color, |s| position(&rows, s))?
        }
    } else {
        let sectors = registry.sectors(scope);
        if let Some(t) = target {
            Some(registry::select(&sectors, t)?)
        } else {
            ui::render(
                &mut io::stderr().lock(),
                &sectors,
                scope,
                home.user.as_deref(),
                color,
            )
            .map_err(|e| e.to_string())?;
            if list {
                return Ok(0);
            }
            if sectors.is_empty() {
                return Err(format!("No available {} destinations", scope.name()));
            }
            ui::prompt(false, args.copy_path, color, |s| {
                registry::select(&sectors, s)
            })?
        }
    };
    selected.map_or(Ok(1), |p| emit(p, args))
}

fn position_shaped(target: &str) -> bool {
    !target.is_empty() && target.bytes().all(|c| c.is_ascii_digit())
}

fn position<'a>(rows: &[(&'a Entry, u64)], target: &str) -> Result<&'a Path, &'static str> {
    if !position_shaped(target) {
        return Err("Expected a positive frequent position");
    }
    let i = target
        .parse::<usize>()
        .ok()
        .and_then(|i| i.checked_sub(1))
        .ok_or("Expected a positive frequent position")?;
    rows.get(i)
        .map(|(entry, _)| entry.path.as_path())
        .ok_or("No such frequent position")
}

fn emit(path: &Path, args: &Cli) -> Result<u8, String> {
    usage::event(
        "project_selection",
        "success",
        json!({"copy_path":args.copy_path,"stage":"path_selected"}),
    );
    if args.copy_path {
        ui::copy_path(path)?;
        return Ok(0);
    }
    if !args.shell_bridge && io::stdout().is_terminal() {
        let binary = std::env::current_exe().map_err(|e| format!("Cannot locate Hop: {e}"))?;
        eprintln!(
            "Selected: {}\nActivate the Hop shell bridge to change this shell's directory:\n{}",
            path.display(),
            shell::activation_command(&binary)
        );
        return Ok(1);
    }
    println!("{}", path.display());
    Ok(if args.shell_bridge {
        shell::JUMP_STATUS
    } else {
        0
    })
}
