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
    if let Some(domain) = args.set_default_domain {
        home.set_default_domain(domain).map_err(|e| e.to_string())?;
        eprintln!("Default domain: {}", domain.name());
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
        None if args
            .target
            .as_deref()
            .is_some_and(|t| t == "~" || Some(Path::new(t)) == home.user.as_deref()) =>
        {
            return emit(&home.directory, &args);
        }
        Some(Action::Path { name }) => println!("{}", registry()?.lookup(name)?.display()),
        Some(Action::Domains) => {
            show_domains(&home, &registry()?, !args.no_color && ui::color_enabled())?
        }
        Some(Action::List {
            domain,
            json: true,
            all_domains,
        }) => {
            let domain = list_domain(&home, *domain, args.favourites || *all_domains)?;
            let registry = registry()?;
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

fn show_domains(home: &Home, registry: &Registry, color: bool) -> Result<(), String> {
    let default = home.default_domain();
    ui::render_domains(
        &mut io::stderr().lock(),
        registry,
        default.as_ref().ok().copied(),
        color,
    )
    .map_err(|e| e.to_string())?;
    if let Err(message) = default {
        eprintln!("{message}");
    }
    Ok(())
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

fn list_domain(home: &Home, domain: Option<Domain>, all: bool) -> Result<Option<Domain>, String> {
    if all || domain.is_some() {
        Ok(domain)
    } else {
        home.default_domain().map(Some)
    }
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

fn select_target<'a>(
    home: &Home,
    registry: &'a Registry,
    raw: &str,
    favourites: bool,
) -> Result<&'a Path, String> {
    let target = raw.trim();
    if let Some((domain, selector)) = registry::domain_selector(target) {
        return registry::select(&registry.sectors(domain), selector, favourites)
            .map_err(str::to_owned);
    }

    // Reserve compact selectors and try spaced names before interpreting them as selectors.
    let name_candidate = |input: &str| {
        !number_shaped(input)
            && (input.contains(char::is_whitespace) || !registry::selector_shaped(input))
    };
    for candidate in [raw, target]
        .into_iter()
        .filter(|input| name_candidate(input))
    {
        if let Some(entry) = registry.find(candidate)? {
            return if favourites && !(entry.is_favourite && entry.domain.is_some()) {
                Err("Destination is not a favourite".into())
            } else {
                Ok(&entry.path)
            };
        }
        if raw == target {
            break;
        }
    }
    if number_shaped(target) {
        let domain = list_domain(home, None, favourites)?;
        let history = history::load(&home.directory, &registry.names).map_err(|e| e.to_string())?;
        let rows = history::ranked(view_entries(registry, domain, favourites), &history);
        return position(&rows, target).map_err(str::to_owned);
    }
    if registry::selector_shaped(target) {
        let sectors = registry.sectors(home.default_domain()?);
        return registry::select(&sectors, target, favourites).map_err(str::to_owned);
    }
    Err(format!("Unknown destination: {raw}"))
}

fn select_domain(registry: &Registry, input: &str) -> Result<Domain, &'static str> {
    let domain = Domain::from_number(input).ok_or("Expected a domain number from 1 to 4")?;
    registry
        .in_domain(Some(domain))
        .any(|entry| entry.available)
        .then_some(domain)
        .ok_or("No available destinations in this domain")
}

fn domain_prompt(home: &Home, registry: &Registry, color: bool) -> Result<Option<Domain>, String> {
    show_domains(home, registry, color)?;
    if !registry
        .entries
        .iter()
        .any(|entry| entry.available && entry.domain.is_some())
    {
        return Err("No available destinations in any domain".into());
    }
    ui::prompt("choose domain", "<number>", color, |input| {
        select_domain(registry, input)
    })
}

fn navigate(home: &Home, registry: &Registry, args: &Cli) -> Result<u8, String> {
    let requested_domain = match args.target.as_deref() {
        Some(target) if !args.frequent && number_shaped(target.trim()) => {
            Some(select_domain(registry, target.trim())?)
        }
        Some(target) => {
            return emit(
                select_target(home, registry, target, args.favourites)?,
                args,
            );
        }
        None => None,
    };
    let color = !args.no_color && ui::color_enabled();
    let list = args.command.is_some();
    let start = (!list && !args.copy_path && io::stdin().is_terminal()).then(Instant::now);
    let domain = match args.command {
        Some(Action::List { domain, .. }) => list_domain(home, domain, args.favourites)?,
        None if requested_domain.is_some() || args.favourites => requested_domain,
        None => domain_prompt(home, registry, color)?,
        _ => unreachable!("only list and jump commands browse"),
    };
    let selected = if domain.is_none() && !args.favourites {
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
        let history = history::load(&home.directory, &registry.names).map_err(|e| e.to_string())?;
        let rows = history::ranked(view_entries(registry, domain, args.favourites), &history);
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
        return ui::prompt(action, "<domain><sector><position>", color, |input| {
            let (selected_domain, selector) =
                registry::domain_selector(input).ok_or("Expected a favourite code such as 2A1")?;
            if domain.is_some_and(|domain| domain != selected_domain) {
                return Err("Choose a favourite from this domain");
            }
            registry::select(&registry.sectors(selected_domain), selector, true)
        });
    }

    let domain = domain.expect("grouped view has a domain");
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
