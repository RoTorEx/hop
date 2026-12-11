use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::cli::{Action, Cli};
use crate::config::{self, Config};
use crate::history;
use crate::home::Home;
use crate::registry::{self, Domain, Entry, Registry};
use crate::{scan, shell, ui, update, usage};
use serde_json::json;

const NO_FAVOURITES: &str =
    "No available favourites. Mark entries with is_starred = true in config.toml.";

pub fn run(args: Cli) -> Result<u8, String> {
    args.validate()?;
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
    if args.verbose {
        eprintln!("Hop home: {}", home.directory.display());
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
    let registry = || -> Result<Registry, String> {
        let registry = Registry::new(&Config::load(&home.directory)?);
        if args.verbose {
            let available = registry
                .entries
                .iter()
                .filter(|entry| entry.available)
                .count();
            eprintln!(
                "Registry: {available} of {} destinations available",
                registry.entries.len()
            );
        }
        Ok(registry)
    };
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
        Some(Action::Init) => {
            let path = home.directory.join("config.toml");
            let created = config::create_example(&home.directory)
                .map_err(|error| format!("Cannot initialize {} ({error})", path.display()))?;
            if created {
                eprintln!("Created example config at {}", path.display());
            } else {
                eprintln!("Config already exists at {}", path.display());
            }
        }
        Some(Action::Config) => {
            Config::load(&home.directory)?;
            eprintln!("{}", home.directory.join("config.toml").display());
        }
        Some(Action::Stats) => stats(&home)?,
        None if args.code.is_none()
            && args
                .target
                .as_deref()
                .is_some_and(|t| t == "~" || Some(Path::new(t)) == home.user.as_deref()) =>
        {
            return emit(&home.directory, &args);
        }
        Some(Action::Path { name }) => println!("{}", registry()?.lookup(name)?.display()),
        Some(Action::Domains) => show_domains(&registry()?, !args.no_color && ui::color_enabled())?,
        Some(Action::List {
            domain, json: true, ..
        }) => {
            let registry = registry()?;
            let domain = list_domain(&registry, domain.as_deref())?;
            let entries: Vec<_> = view_entries(&registry, domain, args.favourites).collect();
            let mut out = io::stdout().lock();
            serde_json::to_writer(&mut out, &entries).map_err(|e| e.to_string())?;
            writeln!(out).map_err(|e| e.to_string())?;
        }
        None | Some(Action::List { json: false, .. }) => {
            return navigate(&home, &registry()?, &args);
        }
    }
    Ok(0)
}

fn show_domains(registry: &Registry, color: bool) -> Result<(), String> {
    ui::render_domains(&mut io::stderr().lock(), registry, color).map_err(|e| e.to_string())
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

/// A list without a domain covers every domain.
fn list_domain(registry: &Registry, token: Option<&str>) -> Result<Option<Domain>, String> {
    token.map(|token| known_domain(registry, token)).transpose()
}

fn known_domain(registry: &Registry, token: &str) -> Result<Domain, String> {
    registry.domain(token).ok_or_else(|| {
        format!(
            "Unknown domain {:?}. Use {} or a full domain name.",
            token.trim(),
            registry.alias_list()
        )
    })
}

fn view_entries(
    registry: &Registry,
    domain: Option<Domain>,
    favourites: bool,
) -> impl Iterator<Item = &Entry> {
    registry
        .in_domain(domain)
        .filter(move |entry| !favourites || (entry.is_favourite && entry.domain.is_some()))
}

/// Rank classified destinations; unclassified legacy entries have no domain to show.
fn ranked<'a>(
    home: &Home,
    registry: &'a Registry,
    domain: Option<Domain>,
    favourites: bool,
) -> Result<Vec<(&'a Entry, u64)>, String> {
    let history = history::load(&home.directory, &registry.names).map_err(|e| e.to_string())?;
    let entries = view_entries(registry, domain, favourites).filter(|e| e.domain.is_some());
    Ok(history::ranked(entries, &history))
}

/// Resolve a code inside a known domain: a group code, or a ranked position with -f.
fn select_code<'a>(
    home: &Home,
    registry: &'a Registry,
    domain: Domain,
    code: &str,
    args: &Cli,
) -> Result<&'a Path, String> {
    let code = code.trim();
    if number_shaped(code) {
        if !args.frequent {
            return Err(format!(
                "Expected a group code such as a1 after {}. Use -f for ranked positions.",
                registry.alias(domain)
            ));
        }
        let rows = ranked(home, registry, Some(domain), args.favourites)?;
        return position(&rows, code).map_err(str::to_owned);
    }
    registry::select(&registry.sectors(domain), code, args.favourites).map_err(str::to_owned)
}

/// Resolve one word that is not a bare domain: `domain/code`, a -f position or a name.
fn select_target<'a>(
    home: &Home,
    registry: &'a Registry,
    raw: &str,
    args: &Cli,
) -> Result<&'a Path, String> {
    let target = raw.trim();
    if let Some((domain, code)) = registry.domain_code(target).filter(|(_, code)| {
        registry::selector_shaped(code) || (args.frequent && number_shaped(code))
    }) {
        return select_code(home, registry, domain, code, args);
    }
    if args.frequent && number_shaped(target) {
        let rows = ranked(home, registry, None, args.favourites)?;
        return position(&rows, target).map_err(str::to_owned);
    }
    for candidate in [raw, target] {
        if let Some(entry) = registry.find(candidate)? {
            return if args.favourites && !(entry.is_favourite && entry.domain.is_some()) {
                Err("Destination is not a favourite".into())
            } else {
                Ok(&entry.path)
            };
        }
        if raw == target {
            break;
        }
    }
    if let Some(hint) = registry.missing_domain_hint(target) {
        return Err(hint);
    }
    if number_shaped(target) {
        return Err(format!(
            "Unknown destination: {target}. Open a domain with {}, or use -f for ranked positions.",
            registry.alias_list()
        ));
    }
    Err(format!("Unknown destination: {raw}"))
}

fn select_domain(registry: &Registry, input: &str) -> Result<Domain, &'static str> {
    let domain = registry.domain(input).ok_or("Unknown domain")?;
    registry
        .in_domain(Some(domain))
        .any(|entry| entry.available)
        .then_some(domain)
        .ok_or("No available destinations in this domain")
}

fn domain_prompt(registry: &Registry, color: bool) -> Result<Option<Domain>, String> {
    show_domains(registry, color)?;
    if !registry
        .entries
        .iter()
        .any(|entry| entry.available && entry.domain.is_some())
    {
        return Err("No available destinations in any domain".into());
    }
    let choices = format!("<{}>", registry.alias_list().replace(", ", "|"));
    ui::prompt("choose domain", &choices, color, |input| {
        select_domain(registry, input)
    })
}

fn navigate(home: &Home, registry: &Registry, args: &Cli) -> Result<u8, String> {
    let requested_domain = match (args.target.as_deref(), args.code.as_deref()) {
        (Some(target), Some(code)) => {
            let domain = known_domain(registry, target)?;
            return emit(select_code(home, registry, domain, code, args)?, args);
        }
        (Some(target), None) => match registry.domain(target) {
            Some(_) => Some(select_domain(registry, target)?),
            None => return emit(select_target(home, registry, target, args)?, args),
        },
        (None, _) => None,
    };
    let color = !args.no_color && ui::color_enabled();
    let list = args.command.is_some();
    let start = (!list && !args.copy_path && io::stdin().is_terminal()).then(Instant::now);
    let domain = match &args.command {
        Some(Action::List { domain, .. }) => list_domain(registry, domain.as_deref())?,
        None if requested_domain.is_some() || args.favourites => requested_domain,
        None => domain_prompt(registry, color)?,
        _ => unreachable!("only list and jump commands browse"),
    };
    // Without a list, a missing domain means the domain picker was canceled.
    let selected = if !list && domain.is_none() && !args.favourites {
        None
    } else {
        browse(home, registry, args, domain, list, color)?
    };
    if list {
        return Ok(0);
    }
    let mode = if args.frequent { "frequent" } else { "default" };
    if let Some(start) = start {
        let result = if selected.is_some() {
            "selected"
        } else {
            "canceled"
        };
        usage::record_search(mode, result, start.elapsed());
    }
    if selected.is_none() {
        usage::event("project_selection", "canceled", json!({"mode":mode}));
    }
    selected.map_or(Ok(1), |path| emit(path, args))
}

fn browse<'a>(
    home: &Home,
    registry: &'a Registry,
    args: &Cli,
    domain: Option<Domain>,
    list: bool,
    color: bool,
) -> Result<Option<&'a Path>, String> {
    let user = home.user.as_deref();
    let action = if args.copy_path { "copy" } else { "jump to" };
    if args.frequent {
        let rows = ranked(home, registry, domain, args.favourites)?;
        let title = if args.favourites {
            "Frequent favourites"
        } else {
            "Frequent projects"
        };
        let title = domain.map_or_else(|| title.to_owned(), |d| format!("{title} ({})", d.name()));
        ui::render_frequent(&mut io::stderr().lock(), &rows, &title, user, color)
            .map_err(|e| e.to_string())?;
        if list {
            return Ok(None);
        }
        if rows.is_empty() {
            return Err(if args.favourites {
                NO_FAVOURITES.into()
            } else {
                "No available destinations in this view".into()
            });
        }
        return ui::prompt(action, "<position>", color, |input| position(&rows, input));
    }

    if args.favourites {
        let rows = registry.favourite_rows(domain);
        ui::render_favourites(&mut io::stderr().lock(), &rows, domain, user, color)
            .map_err(|e| e.to_string())?;
        if list {
            return Ok(None);
        }
        if rows.is_empty() {
            return Err(NO_FAVOURITES.into());
        }
        let choices = if domain.is_some() {
            "<sector><position>"
        } else {
            "<domain>/<sector><position>"
        };
        return ui::prompt(action, choices, color, |input| {
            // Inside one domain's favourites the domain may be omitted.
            let (selected_domain, selector) = match (registry.domain_code(input), domain) {
                (Some(code), _) => code,
                (None, Some(domain)) => (domain, input),
                (None, None) => return Err("Expected a favourite code with its domain"),
            };
            if domain.is_some_and(|domain| domain != selected_domain) {
                return Err("Choose a favourite from this domain");
            }
            registry::select(&registry.sectors(selected_domain), selector, true)
        });
    }

    let Some(domain) = domain else {
        // `hop list` without a domain shows every domain that has a destination.
        let mut out = io::stderr().lock();
        let mut shown = false;
        for domain in Domain::ALL {
            let sectors = registry.sectors(domain);
            if !sectors.is_empty() {
                ui::render(&mut out, &sectors, domain, user, color).map_err(|e| e.to_string())?;
                shown = true;
            }
        }
        if !shown {
            writeln!(out, "No available destinations in any domain").map_err(|e| e.to_string())?;
        }
        return Ok(None);
    };
    let sectors = registry.sectors(domain);
    ui::render(&mut io::stderr().lock(), &sectors, domain, user, color)
        .map_err(|e| e.to_string())?;
    if list {
        return Ok(None);
    }
    ui::prompt(action, "<sector><position>", color, |input| {
        registry::select(&sectors, input, false)
    })
}

fn number_shaped(target: &str) -> bool {
    !target.is_empty() && target.bytes().all(|c| c.is_ascii_digit())
}

fn position<'a>(rows: &[(&'a Entry, u64)], target: &str) -> Result<&'a Path, &'static str> {
    if !number_shaped(target) {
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
    if args.verbose {
        eprintln!("Selected: {}", path.display());
    }
    println!("{}", path.display());
    Ok(if args.shell_bridge {
        shell::JUMP_STATUS
    } else {
        0
    })
}
