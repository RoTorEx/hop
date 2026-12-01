mod usage;
use serde_json::json;
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, ExitCode, Stdio};
use std::time::Instant;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

use hop::{
    APP_NAME, DestinationNames, JumpHistory, ProjectConfig, RankedProject, SCOPED_CONFIG_VERSION,
    Scope, Sector, active_project_paths, cli_home_path, config_path, configured_destinations,
    configured_project_paths, configured_sectors, destination_for_name, destination_names,
    discover_projects, discover_projects_with_progress, group_projects, history_path,
    installation_home, load_default_scope, load_jump_history, load_project_config, load_routing,
    merge_project_config, name_jump_history, parse_choice, rank_projects_by_jumps, record_jump,
    refresh_project_config, routing_path, section_destinations, write_default_scope,
    write_project_config,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASE_BASE_URL: &str = "https://github.com/RoTorEx/hop/releases/latest/download";
const SHELL_BINARY_ENV: &str = "HOP_SHELL_BINARY";

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED: &str = "\x1b[31m";
const CYAN: &str = "\x1b[36m";
const YELLOW: &str = "\x1b[33m";
const GREEN: &str = "\x1b[32m";
const BLUE: &str = "\x1b[94m";
const GRAY: &str = "\x1b[90m";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Jump,
    List,
    Stats,
    Help,
    Version,
    ShellInit,
    Update,
    Config,
    Scan,
    Scopes,
    SetDefaultScope(Scope),
    RecordJump,
    RecordJumpFailed,
}

struct NavigationProjects {
    root: PathBuf,
    scope: Scope,
    names: DestinationNames,
    projects: Vec<PathBuf>,
    sectors: Option<Vec<Sector>>,
    config_source: PathBuf,
}

#[derive(Debug)]
struct Options {
    command: Command,
    scope: Option<Scope>,
    root: Option<PathBuf>,
    target: Option<String>,
    copy_path: bool,
    frequent: bool,
    color: bool,
}

fn main() -> ExitCode {
    let options = match parse_args(env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => return fail(&message, colors_enabled()),
    };
    if options.command == Command::ShellInit {
        return run_cli(options);
    }

    if let Ok(home) = home_dir() {
        usage::init("hop", cli_home_path(&home).join("logs/events.jsonl"));
    }
    let operation = usage::Operation::start("command");
    let result = run_cli(options);
    operation.finish(
        if result == ExitCode::SUCCESS {
            "success"
        } else {
            "error"
        },
        json!({}),
    );
    result
}
fn run_cli(options: Options) -> ExitCode {
    usage::event(
        "command_selected",
        "started",
        json!({"mode":match options.command {Command::Help=>"help",Command::Version=>"version",Command::ShellInit=>"shell_init",Command::Update=>"update",Command::Config=>"config",Command::Scan=>"scan",Command::RecordJump=>"jump_confirmed",Command::RecordJumpFailed=>"jump_failed",Command::Jump=>"navigate",Command::List=>"list",Command::Stats=>"stats",Command::Scopes=>"scopes",Command::SetDefaultScope(_)=>"set_default_scope"},"frequent":options.frequent,"copy_path":options.copy_path}),
    );
    match options.command {
        Command::RecordJumpFailed => {
            usage::event(
                "project_jump",
                "error",
                json!({"error_code":"shell_cd_failed"}),
            );
            ExitCode::SUCCESS
        }
        Command::Help => {
            print_help(options.color);
            ExitCode::SUCCESS
        }
        Command::Version => {
            eprintln!(
                "{} {}",
                paint(options.color, BOLD, &title_case(APP_NAME)),
                paint(options.color, DIM, &format!("v{VERSION}")),
            );
            ExitCode::SUCCESS
        }
        Command::ShellInit => {
            let binary = match shell_binary_path() {
                Ok(binary) => binary,
                Err(message) => return fail(&message, options.color),
            };
            print_shell_init(&binary);
            ExitCode::SUCCESS
        }
        Command::Update => run_update(options.color),
        Command::Config => run_config(options),
        Command::Scan => run_scan(options),
        Command::Scopes => report_scopes(options.color),
        Command::SetDefaultScope(scope) => set_default_scope(scope, options.color),
        Command::RecordJump => run_record_jump(options),
        Command::Jump => run_jump(options),
        Command::List => run_list(options),
        Command::Stats => run_stats(options.color),
    }
}

fn run_update(color: bool) -> ExitCode {
    let release_asset = match release_asset_name() {
        Some(asset) => asset,
        None => {
            return fail(
                "hop update supports Linux and macOS only; on Windows, download the latest hop-windows-x86_64.zip from https://github.com/RoTorEx/hop/releases/latest and replace hop.exe after it exits.",
                color,
            );
        }
    };
    let current_exe = match env::current_exe() {
        Ok(path) => path,
        Err(error) => return fail(&format!("Cannot locate current executable: {error}"), color),
    };
    let update_token = match read_update_token(&current_exe) {
        Ok(token) => token,
        Err(message) => return fail(&message, color),
    };
    let release_url = format!("{RELEASE_BASE_URL}/{release_asset}");

    let temp_dir = env::temp_dir().join(format!("hop-update-{}", std::process::id()));
    if let Err(error) = recreate_dir(&temp_dir) {
        return fail(
            &format!("Cannot prepare {}: {error}", temp_dir.display()),
            color,
        );
    }

    let archive = temp_dir.join(release_asset);
    let extract_dir = temp_dir.join("extract");
    if let Err(error) = fs::create_dir_all(&extract_dir) {
        cleanup_dir(&temp_dir);
        return fail(
            &format!("Cannot prepare {}: {error}", extract_dir.display()),
            color,
        );
    }

    eprintln!(
        "{}",
        paint(color, DIM, &format!("Downloading {release_url}")),
    );
    if let Err(message) = download_release(&release_url, &archive, update_token.as_deref()) {
        cleanup_dir(&temp_dir);
        return fail(&message, color);
    }

    if !run_status(
        ProcessCommand::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&extract_dir),
    ) {
        cleanup_dir(&temp_dir);
        return fail("Could not extract release archive; install tar.", color);
    }

    let updated = extract_dir.join(APP_NAME);
    if !updated.is_file() {
        cleanup_dir(&temp_dir);
        return fail("Release archive did not contain a hop binary.", color);
    }

    if let Err(error) = set_executable(&updated) {
        cleanup_dir(&temp_dir);
        return fail(
            &format!("Cannot prepare updated executable: {error}"),
            color,
        );
    }

    let updated_shell_init = match generate_shell_init(&updated, &current_exe) {
        Ok(shell_init) => shell_init,
        Err(message) => {
            cleanup_dir(&temp_dir);
            return fail(&message, color);
        }
    };

    if let Err(error) = install_updated_binary(&updated, &current_exe) {
        cleanup_dir(&temp_dir);
        return fail(
            &format!("Cannot update {}: {error}", current_exe.display()),
            color,
        );
    }

    if let Err(error) = install_shell_init(&updated_shell_init, &current_exe) {
        cleanup_dir(&temp_dir);
        return fail(
            &format!("Updated the binary but could not refresh shell integration: {error}"),
            color,
        );
    }

    cleanup_dir(&temp_dir);
    eprintln!(
        "{}",
        paint(color, GREEN, &format!("Updated {}", current_exe.display()),),
    );
    ExitCode::SUCCESS
}

fn run_jump(options: Options) -> ExitCode {
    run_navigation(options, true)
}

fn run_list(options: Options) -> ExitCode {
    run_navigation(options, false)
}

fn run_stats(color: bool) -> ExitCode {
    let names = match saved_destination_names() {
        Ok(names) => names,
        Err(message) => return fail(&message, color),
    };
    let mut history = match load_optional_jump_history(&names) {
        Ok(history) => history,
        Err(message) => return fail(&message, color),
    };
    let total: u128 = history
        .projects
        .iter()
        .map(|entry| u128::from(entry.jumps))
        .sum();
    history
        .projects
        .sort_by_key(|entry| std::cmp::Reverse(entry.jumps));
    eprintln!("Total successful jumps: {total}");
    for entry in &history.projects {
        eprintln!(
            "  {}  {}  {}",
            entry.jumps,
            entry.name,
            entry.path.display()
        );
    }

    eprintln!("Interactive search time (retained events, up to 90 days):");
    match usage::search_summary() {
        Ok(summary) if summary.is_empty() => eprintln!("  No recorded searches"),
        Ok(summary) => {
            for ((mode, result), (count, total_ms)) in summary {
                let average_seconds = total_ms as f64 / count as f64 / 1000.0;
                eprintln!("  {mode}, {result}: {count} searches, {average_seconds:.2} s average");
            }
        }
        Err(error) => return fail(&format!("Cannot read search metrics: {error}"), color),
    }
    ExitCode::SUCCESS
}

fn run_navigation(options: Options, interactive: bool) -> ExitCode {
    if let Some(target) = options.target.as_deref() {
        match cli_home_shortcut_path(target) {
            Ok(Some(path)) => return emit_path(&path, options.copy_path, options.color),
            Ok(None) => {}
            Err(message) => return fail(&message, options.color),
        }
    }

    let navigation = match projects_for_jump(options.scope) {
        Ok(projects) => projects,
        Err(message) => return fail(&message, options.color),
    };
    let NavigationProjects {
        root,
        scope,
        names,
        projects,
        sectors: configured_groups,
        config_source,
    } = navigation;

    // A destination name selects across scopes; it is checked before the
    // scope's own view so `hop <name>` works whatever scope is active.
    let numeric = |target: &str| target.trim().chars().all(|ch| ch.is_ascii_digit());
    if let Some(path) = options
        .target
        .as_deref()
        .filter(|target| !numeric(target))
        .and_then(|target| destination_for_name(&names, target))
    {
        if path.is_dir() {
            return emit_path(path, options.copy_path, options.color);
        }
        return fail(
            &format!("{} is registered but not available", path.display()),
            options.color,
        );
    }

    if projects.is_empty() && configured_groups.as_ref().is_none_or(Vec::is_empty) {
        return fail(
            &format!(
                "No available {} projects in {}; edit section items.",
                scope.name(),
                config_source.display()
            ),
            options.color,
        );
    }

    if options.frequent {
        let history = match load_optional_jump_history(&names) {
            Ok(history) => history,
            Err(message) => return fail(&message, options.color),
        };
        let mut destinations = projects;
        if let Some(sectors) = &configured_groups {
            destinations.extend(
                sectors
                    .iter()
                    .filter(|sector| sector.jump_root)
                    .map(|sector| sector.root.clone()),
            );
        }
        destinations.sort();
        destinations.dedup();
        let ranked = rank_projects_by_jumps(destinations, &names, &history);

        if let Some(target) = options.target {
            return choose_frequent_target(&ranked, &target, options.copy_path, options.color);
        }

        render_frequent(&root, &ranked, scope, options.color);
        return if interactive {
            prompt_loop(&options, |input| frequent_path_for_target(&ranked, input))
        } else {
            ExitCode::SUCCESS
        };
    }

    let sectors = configured_groups.unwrap_or_else(|| group_projects(&root, projects));

    if let Some(target) = options.target {
        return choose_target(&sectors, &target, options.copy_path, options.color);
    }

    render(&sectors, scope, options.color);
    if interactive {
        prompt_loop(&options, |input| {
            let choice = parse_choice(input).map_err(|error| error.message())?;
            path_for_choice(&sectors, choice)
        })
    } else {
        ExitCode::SUCCESS
    }
}

fn run_record_jump(options: Options) -> ExitCode {
    let Some(target) = options.target else {
        return fail("--record-jump requires a project path", options.color);
    };
    let project = PathBuf::from(target);
    if !project.is_dir() {
        return ExitCode::SUCCESS;
    }
    let home = match home_dir() {
        Ok(home) => home,
        Err(message) => return fail(&message, options.color),
    };

    let config = load_saved_config(&home).ok().and_then(|(_, config)| config);
    let names = config
        .as_ref()
        .map(|config| destination_names(&configured_destinations(config)))
        .unwrap_or_default();
    if !project.join(".git").exists() {
        let configured_root = config.is_some_and(|config| {
            if config.version == SCOPED_CONFIG_VERSION {
                config
                    .sections
                    .iter()
                    .any(|section| section.jump_root && section.root == project)
            } else {
                config
                    .sections
                    .iter()
                    .any(|section| section.root == project)
            }
        });
        if !configured_root {
            return ExitCode::SUCCESS;
        }
    }

    usage::event(
        "project_jump",
        "success",
        json!({"stage":"shell_cd_completed"}),
    );
    match record_jump(&history_path(&home), &names, &project) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(
            &format!("Cannot update jump history: {error}"),
            options.color,
        ),
    }
}

fn local_drive_roots() -> Result<Vec<PathBuf>, String> {
    // DriveInfo distinguishes fixed disks from removable and mapped network drives.
    let output = ProcessCommand::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference = 'Stop'; [System.IO.DriveInfo]::GetDrives() | Where-Object { $_.DriveType -eq 'Fixed' -and $_.IsReady } | ForEach-Object { $_.Name }"])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Cannot find local disks using PowerShell: {error}"))?;
    if !output.status.success() {
        return Err("Cannot find local disks using PowerShell.".to_owned());
    }
    parse_local_drive_roots(&String::from_utf8_lossy(&output.stdout))
}

fn parse_local_drive_roots(output: &str) -> Result<Vec<PathBuf>, String> {
    let mut roots = Vec::new();
    for line in output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let bytes = line.as_bytes();
        if bytes.len() != 3 || !bytes[0].is_ascii_alphabetic() || &bytes[1..] != b":\\" {
            return Err("PowerShell returned an invalid local disk path.".to_owned());
        }
        roots.push(PathBuf::from(line.to_ascii_uppercase()));
    }
    roots.sort();
    roots.dedup();
    if roots.is_empty() {
        return Err("No ready local disks found.".to_owned());
    }
    Ok(roots)
}

fn discover_config_projects(
    roots: &[PathBuf],
    color: bool,
    show_progress: bool,
) -> io::Result<Vec<PathBuf>> {
    let mut projects = Vec::new();
    for root in roots {
        if show_progress {
            eprintln!(
                "{}",
                paint(color, DIM, &format!("Scanning {}…", root.display()))
            );
        }
        projects.extend(discover_projects(root).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", root.display()))
        })?);
    }
    projects.sort();
    projects.dedup();
    Ok(projects)
}

fn run_config(options: Options) -> ExitCode {
    run_discovery(options, false)
}

fn run_scan(options: Options) -> ExitCode {
    run_discovery(options, true)
}

fn run_discovery(options: Options, report_only: bool) -> ExitCode {
    let home = match home_dir() {
        Ok(home) => home,
        Err(message) => return fail(&message, options.color),
    };
    let (path, existing) = match load_saved_config(&home) {
        Ok(saved) => saved,
        Err(message) => return fail(&message, options.color),
    };
    if !report_only
        && existing
            .as_ref()
            .is_some_and(|config| config.version == SCOPED_CONFIG_VERSION)
    {
        if options.root.is_some() {
            return fail(
                "Use hop scan --root to inspect a directory with a scoped config.",
                options.color,
            );
        }
        eprintln!(
            "Edit {} to change scopes. Run hop scan to find candidates.",
            path.display()
        );
        return ExitCode::SUCCESS;
    }

    let scan_all_drives = options.root.is_none()
        && existing.as_ref().map_or(cfg!(windows), |config| {
            config.scan_all_drives || (cfg!(windows) && config.scan_root.is_none())
        });
    let root = options
        .root
        .or_else(|| {
            existing
                .as_ref()
                .and_then(|config| config.scan_root.clone())
        })
        .unwrap_or_else(|| home.clone());

    let roots = if scan_all_drives {
        match local_drive_roots() {
            Ok(roots) => roots,
            Err(message) => return fail(&message, options.color),
        }
    } else {
        vec![root.clone()]
    };
    let result = if report_only {
        scan_with_progress(&roots)
    } else {
        discover_config_projects(&roots, options.color, scan_all_drives)
    };
    let projects = match result {
        Ok(projects) => projects,
        Err(error) => {
            return fail(&format!("Cannot scan projects: {error}"), options.color);
        }
    };

    if report_only {
        print_scan_report(existing.as_ref(), &roots, &projects);
        return ExitCode::SUCCESS;
    }

    let previous_count = existing
        .as_ref()
        .map_or(0, |config| configured_project_paths(config).len());
    let mut config = match existing {
        Some(config) if config.version >= 4 => refresh_project_config(config, projects),
        legacy => merge_project_config(legacy, root.clone(), projects),
    };
    if scan_all_drives {
        config.scan_root = None;
        config.scan_all_drives = true;
    } else {
        config.scan_root = Some(root);
        config.scan_all_drives = false;
    }
    let total = configured_project_paths(&config).len();

    if let Err(error) = write_project_config(&path, &config) {
        return fail(
            &format!("Cannot write {}: {error}", path.display()),
            options.color,
        );
    }

    eprintln!(
        "{}",
        paint(
            options.color,
            GREEN,
            &format!(
                "Updated {} ({total} configured projects, {} added)",
                path.display(),
                total.saturating_sub(previous_count)
            ),
        ),
    );
    eprintln!(
        "{}",
        paint(
            options.color,
            DIM,
            "Sections are grouped by project parent; add paths to `excluded` to keep them hidden.",
        ),
    );
    ExitCode::SUCCESS
}

fn scan_with_progress(roots: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    use std::collections::BTreeSet;
    use std::time::Duration;

    let terminal = io::stderr().is_terminal();
    let mut all = BTreeSet::new();
    for root in roots {
        eprintln!("Scanning {}", root.display());
        let mut last_update = Instant::now();
        let mut frame = 0;
        let mut counts = (0, 0);
        let result = discover_projects_with_progress(root, |visited, repositories| {
            counts = (visited, repositories);
            if terminal && last_update.elapsed() >= Duration::from_millis(100) {
                let bar = format!("{}#{}", " ".repeat(frame), " ".repeat(15 - frame));
                eprint!("\r[{bar}] {visited} directories, {repositories} repositories");
                let _ = io::stderr().flush();
                frame = (frame + 1) % 16;
                last_update = Instant::now();
            }
        });
        let (visited, repositories) = counts;
        if terminal {
            eprint!("\r");
        }
        eprintln!(
            "[{}] {visited} directories, {repositories} repositories",
            if result.is_ok() {
                "################"
            } else {
                "scan failed     "
            }
        );
        all.extend(result.map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", root.display()))
        })?);
    }
    Ok(all.into_iter().collect())
}

fn print_scan_report(config: Option<&ProjectConfig>, roots: &[PathBuf], projects: &[PathBuf]) {
    use std::collections::{BTreeMap, BTreeSet};

    let identity = |path: &Path| {
        for parent in path.ancestors() {
            if let Ok(resolved) = fs::canonicalize(parent) {
                return resolved.join(path.strip_prefix(parent).expect("path ancestor"));
            }
        }
        path.to_path_buf()
    };

    let registered: BTreeSet<_> = config.map_or_else(BTreeSet::new, |config| {
        if config.version == SCOPED_CONFIG_VERSION {
            config
                .sections
                .iter()
                .flat_map(section_destinations)
                .collect()
        } else {
            configured_project_paths(config).into_iter().collect()
        }
    });
    let jump_roots: BTreeSet<_> = config
        .into_iter()
        .flat_map(|config| &config.sections)
        .filter(|section| section.jump_root)
        .map(|section| &section.root)
        .collect();
    let scan_roots = roots.iter().map(|root| identity(root)).collect::<Vec<_>>();
    let mut missing = 0;
    for path in &registered {
        let available = if jump_roots.contains(path) {
            path.is_dir()
        } else {
            path.join(".git").exists()
        };
        if !available
            && scan_roots
                .iter()
                .any(|root| identity(path).starts_with(root))
        {
            eprintln!("Unavailable: {}", path.display());
            missing += 1;
        }
    }
    let registered_by_identity: BTreeMap<_, _> = registered
        .iter()
        .map(|path| (identity(path), path))
        .collect();
    let excluded: BTreeSet<_> = config
        .into_iter()
        .flat_map(|config| &config.excluded)
        .map(|path| identity(path))
        .collect();
    let mut candidates = 0;
    for project in projects {
        let project_identity = identity(project);
        if excluded.contains(&project_identity)
            || registered_by_identity.contains_key(&project_identity)
        {
            continue;
        }
        if let Some(owner) = project_identity
            .ancestors()
            .skip(1)
            .find_map(|ancestor| registered_by_identity.get(ancestor))
        {
            eprintln!("Inside {}: {}", owner.display(), project.display());
        } else {
            eprintln!("Candidate: {}", project.display());
            candidates += 1;
        }
    }
    eprintln!(
        "Found {} repositories, {candidates} candidates, {missing} unavailable destinations. Configuration unchanged.",
        projects.len()
    );
}

fn projects_for_jump(scope: Option<Scope>) -> Result<NavigationProjects, String> {
    let home = home_dir()?;
    let (path, mut config) = require_saved_config(&home)?;
    let scope = match scope {
        Some(explicit) => explicit,
        None => load_default_scope(&home)?,
    };
    validate_view_scope(&path, &config, scope)?;
    // Names cover every scope so a count never depends on the active view.
    let names = destination_names(&configured_destinations(&config));
    if config.version == SCOPED_CONFIG_VERSION {
        config.sections.retain(|section| section.scope == scope);
    }
    let sectors = (config.version >= 4).then(|| configured_sectors(&home, &config));
    let projects = sectors.as_ref().map_or_else(
        || active_project_paths(&config),
        |sectors| {
            sectors
                .iter()
                .flat_map(|sector| sector.paths.iter().cloned())
                .collect()
        },
    );
    Ok(NavigationProjects {
        root: home,
        scope,
        names,
        projects,
        sectors,
        config_source: path,
    })
}

fn require_saved_config(home: &Path) -> Result<(PathBuf, ProjectConfig), String> {
    let (path, config) = load_saved_config(home)?;
    match config {
        Some(config) => Ok((path, config)),
        None => Err(format!(
            "Project config not found at {}; run `hop config` first.",
            path.display()
        )),
    }
}

fn validate_view_scope(path: &Path, config: &ProjectConfig, scope: Scope) -> Result<(), String> {
    if config.version != SCOPED_CONFIG_VERSION && scope != Scope::Personal {
        return Err(format!(
            "The {} scope requires a version 5 config at {}.",
            scope.name(),
            path.display()
        ));
    }
    Ok(())
}

fn set_default_scope(scope: Scope, color: bool) -> ExitCode {
    let result = (|| {
        let home = home_dir()?;
        let (path, config) = require_saved_config(&home)?;
        validate_view_scope(&path, &config, scope)?;
        write_default_scope(&home, scope)
            .map_err(|error| format!("Cannot save default scope: {error}"))
    })();
    if let Err(message) = result {
        return fail(&message, color);
    }
    eprintln!("Default scope: {}", scope.name());
    ExitCode::SUCCESS
}

fn report_scopes(color: bool) -> ExitCode {
    let result = (|| {
        let home = home_dir()?;
        let (path, config) = require_saved_config(&home)?;
        let default = load_default_scope(&home)?;
        validate_view_scope(&path, &config, default)?;
        Ok::<_, String>((config, default))
    })();
    let (config, default) = match result {
        Ok(result) => result,
        Err(message) => return fail(&message, color),
    };
    eprintln!(
        "{:<8} {:>8} {:>9}  DEFAULT",
        "SCOPE", "PROJECTS", "AVAILABLE"
    );
    for scope in Scope::ALL {
        let projects = if config.version == SCOPED_CONFIG_VERSION {
            config
                .sections
                .iter()
                .filter(|section| section.scope == scope)
                .flat_map(|section| section.items.iter().map(|item| section.root.join(item)))
                .collect()
        } else if scope == Scope::Personal {
            configured_project_paths(&config)
        } else {
            Vec::new()
        };
        let available = projects
            .iter()
            .filter(|path| path.join(".git").exists())
            .count();
        let marker = if scope == default { "*" } else { "" };
        eprintln!(
            "{:<8} {:>8} {:>9}  {marker}",
            scope.name(),
            projects.len(),
            available
        );
    }
    ExitCode::SUCCESS
}

fn load_saved_config(home: &Path) -> Result<(PathBuf, Option<ProjectConfig>), String> {
    let settings_path = config_path(home);
    let config = load_optional_project_config(&settings_path)?;
    let routing = routing_path(home);
    if routing
        .try_exists()
        .map_err(|error| format!("Cannot access {}: {error}", routing.display()))?
    {
        let config = load_routing(&routing, config)?;
        return Ok((routing, Some(config)));
    }
    Ok((settings_path, config))
}

fn load_optional_project_config(path: &Path) -> Result<Option<ProjectConfig>, String> {
    match load_project_config(path) {
        Ok(config) => Ok(Some(config)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

fn saved_destination_names() -> Result<DestinationNames, String> {
    let Ok(home) = home_dir() else {
        return Ok(DestinationNames::new());
    };
    let (_, config) = load_saved_config(&home)?;
    Ok(config
        .map(|config| destination_names(&configured_destinations(&config)))
        .unwrap_or_default())
}

fn load_optional_jump_history(names: &DestinationNames) -> Result<JumpHistory, String> {
    let Ok(home) = home_dir() else {
        return Ok(JumpHistory::default());
    };
    let path = history_path(&home);
    match load_jump_history(&path) {
        Ok(history) => Ok(name_jump_history(history, names)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(JumpHistory::default()),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

fn home_dir() -> Result<PathBuf, String> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{variable} is not set"))
}

fn cli_home_shortcut_path(target: &str) -> Result<Option<PathBuf>, String> {
    if target == "~" {
        return home_dir().map(|home| Some(cli_home_path(&home)));
    }

    let Ok(home) = home_dir() else {
        return Ok(None);
    };

    Ok(cli_home_shortcut_path_for_home(target, &home))
}

fn cli_home_shortcut_path_for_home(target: &str, home: &Path) -> Option<PathBuf> {
    if target == "~" || Path::new(target) == home {
        Some(cli_home_path(home))
    } else {
        None
    }
}

fn prompt_loop<'a>(
    options: &Options,
    resolve: impl Fn(&str) -> Result<&'a Path, &'static str>,
) -> ExitCode {
    let terminal = io::stdin().is_terminal();
    let start = (terminal && !options.copy_path).then(Instant::now);
    let (mode, selector) = if options.frequent {
        ("frequent", "<position>")
    } else {
        ("default", "<sector><position>")
    };
    let record_search = |result| {
        if let Some(start) = start {
            usage::record_search(mode, result, start.elapsed());
        }
    };

    loop {
        eprint!(
            "  {} {} {}: ",
            paint(options.color, BLUE, ">"),
            paint(
                options.color,
                BOLD,
                if options.copy_path { "copy" } else { "jump to" }
            ),
            paint(options.color, DIM, selector),
        );
        if io::stderr().flush().is_err() {
            return ExitCode::from(1);
        }

        let input = match read_choice() {
            Ok(input) => input,
            Err(_) => return ExitCode::from(1),
        };
        if input.is_empty() {
            record_search("canceled");
            usage::event("project_selection", "canceled", json!({"mode": mode}));
            return ExitCode::from(1);
        }

        match resolve(&input) {
            Ok(path) => {
                record_search("selected");
                return emit_path(path, options.copy_path, options.color);
            }
            Err(message) => warn(message, options.color),
        }
    }
}

fn choose_frequent_target(
    projects: &[RankedProject],
    target: &str,
    copy_path: bool,
    color: bool,
) -> ExitCode {
    match frequent_path_for_target(projects, target) {
        Ok(path) => emit_path(path, copy_path, color),
        Err(message) => fail(message, color),
    }
}

fn frequent_path_for_target<'a>(
    projects: &'a [RankedProject],
    target: &str,
) -> Result<&'a Path, &'static str> {
    let target = target.trim();
    if target.is_empty() {
        return Err("empty input cancels");
    }
    if !target.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("expected a positive project position, for example 1");
    }
    let position = target
        .parse::<usize>()
        .map_err(|_| "expected a positive project position, for example 1")?;
    if position == 0 {
        return Err("project position starts at 1");
    }

    projects
        .get(position - 1)
        .map(|project| project.path.as_path())
        .ok_or("No such project")
}

fn choose_target(sectors: &[Sector], target: &str, copy_path: bool, color: bool) -> ExitCode {
    let choice = match parse_choice(target) {
        Ok(choice) => choice,
        Err(error) => {
            return fail(
                &format!(
                    "No destination is named `{}`, and as a selector: {}",
                    target.trim(),
                    error.message()
                ),
                color,
            );
        }
    };

    match path_for_choice(sectors, choice) {
        Ok(path) => emit_path(path, copy_path, color),
        Err(message) => fail(message, color),
    }
}

fn path_for_choice(
    sectors: &[Sector],
    choice: hop::Choice,
) -> Result<&std::path::Path, &'static str> {
    let Some(sector) = sectors.get(choice.sector_index) else {
        return Err("No such sector");
    };
    let Some(project_index) = choice.project_index else {
        return sector
            .jump_root
            .then_some(sector.root.as_path())
            .ok_or("No jump configured for this section root");
    };
    let Some(path) = sector.paths.get(project_index) else {
        return Err("No such project");
    };

    Ok(path)
}

fn emit_path(path: &std::path::Path, copy_path: bool, color: bool) -> ExitCode {
    usage::event(
        "project_selection",
        "success",
        json!({"copy_path":copy_path,"stage":"path_selected"}),
    );
    if copy_path {
        return copy_to_clipboard(path, color);
    }

    if io::stdout().is_terminal() {
        eprintln!(
            "{}",
            paint(
                color,
                YELLOW,
                "Shell integration is not active, so the hop executable cannot change this shell's directory.",
            ),
        );
        eprintln!(
            "Selected: {}\nActivate it with: {}",
            path.display(),
            shell_activation_command(),
        );
        return ExitCode::from(1);
    }

    println!("{}", path.display());
    ExitCode::SUCCESS
}

fn copy_to_clipboard(path: &std::path::Path, color: bool) -> ExitCode {
    let value = path.display().to_string();
    #[cfg(windows)]
    let commands: &[(&str, &[&str])] = &[(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::InputEncoding = [System.Text.UTF8Encoding]::new(); Set-Clipboard -Value ([Console]::In.ReadToEnd())",
        ],
    )];
    #[cfg(not(windows))]
    let commands: &[(&str, &[&str])] = &[
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];

    for (program, args) in commands {
        let Ok(mut child) = ProcessCommand::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };

        let Some(mut stdin) = child.stdin.take() else {
            continue;
        };
        if stdin.write_all(value.as_bytes()).is_err() {
            continue;
        }
        drop(stdin);

        match child.wait() {
            Ok(status) if status.success() => {
                eprintln!(
                    "  {} {}",
                    paint(color, GREEN, "copied"),
                    paint(color, DIM, &value),
                );
                return ExitCode::SUCCESS;
            }
            _ => continue,
        }
    }

    fail(
        "Could not copy path; Windows requires PowerShell with Set-Clipboard; Unix requires pbcopy, wl-copy, xclip, or xsel.",
        color,
    )
}

fn release_asset_name() -> Option<&'static str> {
    release_asset_name_for(env::consts::OS, env::consts::ARCH)
}

fn release_asset_name_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("hop-linux-x86_64.tar.gz"),
        ("linux", "aarch64") => Some("hop-linux-aarch64.tar.gz"),
        ("linux", "arm") => Some("hop-linux-armv7.tar.gz"),
        ("macos", "x86_64") => Some("hop-macos-x86_64.tar.gz"),
        ("macos", "aarch64") => Some("hop-macos-aarch64.tar.gz"),
        _ => None,
    }
}

fn read_update_token(current_exe: &Path) -> Result<Option<String>, String> {
    let Some(install_home) = installation_home(current_exe) else {
        return Ok(None);
    };
    let token_file = install_home.join("gh-token");
    let token = match fs::read_to_string(&token_file) {
        Ok(token) => token,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => {
            return Err(
                "Cannot read stored GitHub token; rerun the installer with GH_INSTALLER_TOKEN."
                    .to_owned(),
            );
        }
    };
    let token = token.trim();
    if token.is_empty() {
        return Ok(None);
    }
    if token.contains(['\r', '\n']) {
        return Err(
            "Stored GitHub token is invalid; rerun the installer with GH_INSTALLER_TOKEN."
                .to_owned(),
        );
    }

    Ok(Some(token.to_owned()))
}

fn download_release(
    url: &str,
    destination: &Path,
    update_token: Option<&str>,
) -> Result<(), String> {
    if let Some(token) = update_token {
        if !command_exists("curl") {
            return Err("Authenticated updates require curl; install curl and retry.".to_owned());
        }
        if run_curl_config(&authenticated_curl_config(url, destination, token)) {
            return Ok(());
        }
        return Err(
            "Could not download latest release with stored GitHub token; rerun the installer with GH_INSTALLER_TOKEN or check token access."
                .to_owned(),
        );
    }

    if run_status(
        ProcessCommand::new("curl")
            .arg("-fsSL")
            .arg(url)
            .arg("-o")
            .arg(destination),
    ) {
        return Ok(());
    }

    if run_status(
        ProcessCommand::new("wget")
            .arg("-qO")
            .arg(destination)
            .arg(url),
    ) {
        return Ok(());
    }

    Err("Could not download latest release; install curl or wget.".to_owned())
}

fn authenticated_curl_config(url: &str, destination: &Path, token: &str) -> String {
    format!(
        "fail\nshow-error\nsilent\nlocation\nurl = \"{}\"\noutput = \"{}\"\nheader = \"Authorization: Bearer {}\"\n",
        curl_config_quote(url),
        curl_config_quote(&destination.display().to_string()),
        curl_config_quote(token),
    )
}

fn curl_config_quote(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn run_curl_config(config: &str) -> bool {
    let Ok(mut child) = ProcessCommand::new("curl")
        .arg("-K")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let Some(mut stdin) = child.stdin.take() else {
        return false;
    };
    if stdin.write_all(config.as_bytes()).is_err() {
        return false;
    }
    drop(stdin);

    match child.wait() {
        Ok(status) => status.success(),
        Err(_) => false,
    }
}

fn command_exists(program: &str) -> bool {
    ProcessCommand::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn install_updated_binary(source: &Path, destination: &Path) -> io::Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("executable has no parent directory"))?;
    let temp_destination = parent.join(format!(".hop-update-{}", std::process::id()));

    let result = (|| {
        fs::copy(source, &temp_destination)?;
        set_executable(&temp_destination)?;
        fs::rename(&temp_destination, destination)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_destination);
    }

    result
}

fn generate_shell_init(binary: &Path, installed_binary: &Path) -> Result<Vec<u8>, String> {
    let output = ProcessCommand::new(binary)
        .arg("--shell-init")
        .env(SHELL_BINARY_ENV, installed_binary)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Cannot generate updated shell integration: {error}"))?;

    if !output.status.success() || output.stdout.is_empty() {
        return Err("Updated binary could not generate shell integration.".to_owned());
    }

    Ok(output.stdout)
}

fn install_shell_init(contents: &[u8], installed_binary: &Path) -> io::Result<()> {
    let install_home = installation_home(installed_binary)
        .ok_or_else(|| io::Error::other("executable has no parent directory"))?;
    let destination = install_home.join("init.zsh");
    let temporary = install_home.join(format!(".hop-init-update-{}", std::process::id()));

    let result = (|| {
        fs::write(&temporary, contents)?;
        set_shell_init_permissions(&temporary)?;
        fs::rename(&temporary, destination)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result
}

fn recreate_dir(path: &Path) -> io::Result<()> {
    cleanup_dir(path);
    fs::create_dir_all(path)
}

fn cleanup_dir(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

fn run_status(command: &mut ProcessCommand) -> bool {
    match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(status) => status.success(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => false,
    }
}

#[cfg(unix)]
fn set_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(unix)]
fn set_shell_init_permissions(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o644))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn set_shell_init_permissions(_path: &Path) -> io::Result<()> {
    Ok(())
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut command = Command::Jump;
    let mut scope = None;
    let mut root = None;
    let mut target = None;
    let mut copy_path = false;
    let mut frequent = false;
    let mut color = colors_enabled();
    let mut args = args.peekable();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => command = Command::Help,
            "-v" | "-V" | "--version" => command = Command::Version,
            "--shell-init" => command = Command::ShellInit,
            "--copy-path" => copy_path = true,
            "--frequent" => frequent = true,
            "--record-jump-failed" => command = Command::RecordJumpFailed,
            "--record-jump" => {
                if command != Command::Jump || target.is_some() {
                    return Err(format!("unexpected argument: {arg}"));
                }
                let Some(value) = args.next() else {
                    return Err("--record-jump requires a project path".to_owned());
                };
                command = Command::RecordJump;
                target = Some(value);
            }
            "--no-color" => color = false,
            "--scope" => {
                if scope.is_some() {
                    return Err("--scope can be specified only once".to_owned());
                }
                scope = Some(
                    args.next()
                        .as_deref()
                        .and_then(Scope::from_name)
                        .ok_or_else(|| "--scope requires personal, work or archive".to_owned())?,
                );
            }
            "--set-default-scope" if target.is_none() && command == Command::Jump => {
                let selected = args
                    .next()
                    .as_deref()
                    .and_then(Scope::from_name)
                    .ok_or_else(|| {
                        "--set-default-scope requires personal, work or archive".to_owned()
                    })?;
                command = Command::SetDefaultScope(selected);
            }
            "--root" => {
                let Some(value) = args.next() else {
                    return Err("--root requires a directory".to_owned());
                };
                root = Some(PathBuf::from(value));
            }
            _ if arg.starts_with("--root=") => {
                let value = arg
                    .split_once('=')
                    .map(|(_, value)| value)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| "--root requires a directory".to_owned())?;
                root = Some(PathBuf::from(value));
            }
            _ if arg.starts_with('-') => return Err(format!("unknown argument: {arg}")),
            "scan" if target.is_none() && command == Command::Jump => command = Command::Scan,
            "scopes" if target.is_none() && command == Command::Jump => command = Command::Scopes,
            "config" if target.is_none() => {
                if command != Command::Jump {
                    return Err(format!("unexpected argument: {arg}"));
                }
                command = Command::Config;
            }
            "list" if target.is_none() => {
                if command != Command::Jump {
                    return Err(format!("unexpected argument: {arg}"));
                }
                command = Command::List;
            }
            "stats" if target.is_none() => {
                if command != Command::Jump {
                    return Err(format!("unexpected argument: {arg}"));
                }
                command = Command::Stats;
            }
            "update" if target.is_none() => {
                if command != Command::Jump {
                    return Err(format!("unexpected argument: {arg}"));
                }
                command = Command::Update;
            }
            _ => {
                if matches!(
                    command,
                    Command::List
                        | Command::Stats
                        | Command::Scan
                        | Command::Update
                        | Command::Config
                        | Command::Scopes
                        | Command::SetDefaultScope(_)
                        | Command::RecordJump
                ) {
                    return Err(format!("unexpected argument: {arg}"));
                }
                if target.is_some() {
                    return Err(format!("unexpected argument: {arg}"));
                }
                target = Some(arg);
            }
        }
    }

    if command == Command::Stats && (copy_path || frequent) {
        return Err("hop stats accepts only --no-color".to_owned());
    }

    if command == Command::Scan && (copy_path || frequent) {
        return Err("hop scan accepts --root and --no-color".to_owned());
    }
    if matches!(command, Command::Scopes | Command::SetDefaultScope(_)) && (copy_path || frequent) {
        return Err("Scope management accepts only --no-color".to_owned());
    }
    if scope.is_some() && !matches!(command, Command::Jump | Command::List | Command::Help) {
        return Err("--scope is only supported for jumps and hop list".to_owned());
    }
    if root.is_some() && !matches!(command, Command::Config | Command::Scan) {
        return Err("--root is only supported by `hop scan --root <dir>` and legacy `hop config --root <dir>`".to_owned());
    }

    Ok(Options {
        command,
        scope,
        root,
        target,
        copy_path,
        frequent,
        color,
    })
}

fn render(sectors: &[Sector], scope: Scope, color: bool) {
    eprintln!();
    eprintln!(
        "  {} {} {}",
        paint(color, YELLOW, "*"),
        paint(color, BOLD, &title_case(APP_NAME)),
        paint(color, DIM, &format!("(v{VERSION})")),
    );
    eprintln!();
    eprintln!(
        "  {} {} {}",
        paint(color, DIM, "--------------"),
        paint(color, BLUE, &format!("Projects ({})", scope.name())),
        paint(color, DIM, "--------------"),
    );

    for sector in sectors {
        eprintln!();
        eprintln!(
            "  {}.  {} {}",
            paint(color, YELLOW, &sector.label),
            paint(color, BOLD, &sector.name),
            paint(color, GRAY, &format!("({})", sector.above)),
        );

        for (index, path) in sector.paths.iter().enumerate() {
            let name = sector.item_names.get(index).map_or_else(
                || {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("?")
                },
                String::as_str,
            );
            eprintln!(
                "     {} {}",
                paint(color, CYAN, &format!("{:>2})", index + 1)),
                paint(color, GREEN, name),
            );
        }
    }

    eprintln!();
}

fn render_frequent(scan_root: &Path, projects: &[RankedProject], scope: Scope, color: bool) {
    eprintln!();
    eprintln!(
        "  {} {} {}",
        paint(color, YELLOW, "*"),
        paint(color, BOLD, &title_case(APP_NAME)),
        paint(color, DIM, &format!("(v{VERSION})")),
    );
    eprintln!();
    eprintln!(
        "  {} {} {}",
        paint(color, DIM, "-----------"),
        paint(
            color,
            BLUE,
            &format!("Frequent projects ({})", scope.name())
        ),
        paint(color, DIM, "-----------"),
    );
    eprintln!();

    let position_width = projects.len().to_string().len().max(1);
    let jump_width = projects
        .iter()
        .map(|project| project.jumps.to_string().len())
        .max()
        .unwrap_or(1);

    for (index, project) in projects.iter().enumerate() {
        let name = project
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("?");
        let location = project_parent_display(scan_root, &project.path);
        eprintln!(
            "  {} {} {} {}",
            paint(color, CYAN, &format!("{:>position_width$})", index + 1)),
            paint(color, GREEN, name),
            paint(color, GRAY, &format!("({location})")),
            paint(
                color,
                DIM,
                &format!(
                    "{:>jump_width$} {}",
                    project.jumps,
                    if project.jumps == 1 { "jump" } else { "jumps" }
                ),
            ),
        );
    }

    eprintln!();
}

fn project_parent_display(scan_root: &Path, project: &Path) -> String {
    let parent = project.parent().unwrap_or_else(|| Path::new("/"));
    let display = match parent.strip_prefix(scan_root) {
        Ok(relative) if relative.as_os_str().is_empty() => "~".to_owned(),
        Ok(relative) => format!("~/{}", relative.display()),
        Err(_) => parent.display().to_string(),
    };

    if display.ends_with('/') {
        display
    } else {
        format!("{display}/")
    }
}

fn read_choice() -> io::Result<String> {
    if io::stdin().is_terminal() {
        return read_terminal_choice();
    }
    let mut buf = String::new();
    io::stdin().read_line(&mut buf)?;
    Ok(buf.trim().to_owned())
}

struct RawInput;

impl Drop for RawInput {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
    }
}

fn read_terminal_choice() -> io::Result<String> {
    enable_raw_mode()?;
    let _raw_input = RawInput;
    let mut input = String::new();
    let mut output = io::stderr().lock();
    loop {
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Esc => {
                write!(output, "\r\n")?;
                output.flush()?;
                return Ok(String::new());
            }
            KeyCode::Enter => {
                write!(output, "\r\n")?;
                output.flush()?;
                return Ok(input.trim().to_owned());
            }
            KeyCode::Char('c' | 'd') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                write!(output, "\r\n")?;
                output.flush()?;
                return Ok(String::new());
            }
            KeyCode::Backspace if !input.is_empty() => {
                input.pop();
                write!(output, "\x08 \x08")?;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                for _ in input.chars() {
                    write!(output, "\x08 \x08")?;
                }
                input.clear();
            }
            KeyCode::Char(ch)
                if ch.is_ascii()
                    && !ch.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                input.push(ch);
                write!(output, "{ch}")?;
            }
            _ => {}
        }
        output.flush()?;
    }
}

fn fail(message: &str, color: bool) -> ExitCode {
    usage::event(
        "command_failure",
        "error",
        json!({"error_code":"operation_failed"}),
    );
    eprintln!("{}", paint(color, RED, message));
    ExitCode::from(1)
}

fn warn(message: &str, color: bool) {
    eprintln!(
        "  {} {}",
        paint(color, RED, "x"),
        paint(color, RED, message)
    );
}

fn paint(color: bool, code: &str, value: &str) -> String {
    if color {
        format!("{code}{value}{RESET}")
    } else {
        value.to_owned()
    }
}

fn colors_enabled() -> bool {
    env::var_os("NO_COLOR").is_none()
        && env::var("TERM").map_or(true, |terminal| terminal != "dumb")
}

fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => value.to_owned(),
    }
}

fn print_help(color: bool) {
    eprintln!(
        "{} {}

Tiny interactive project navigator for shells on local machines, VMs, and VPS hosts.

{}:
    hop [<target>] [--copy-path] [--frequent] [--no-color] [--scope <scope>]
    hop list [--frequent] [--no-color] [--scope <scope>]
    hop scopes [--no-color]
    hop --set-default-scope <scope>
    hop scan [--root <dir>]
    hop stats [--no-color]
    hop ~
    hop config [--root <dir>]
    hop update
    hop --version

{}:
    list             Print the project list without prompting for a selection
    scopes           Show all scopes, their project counts and the default
    scan             Find Git repositories and report differences without changing config
    stats            Show local jump counts and interactive search times
    config           Locate and validate a scoped config, or refresh a legacy config
    update           Update this executable from the latest GitHub release

{}:
    --copy-path      Copy the selected path instead of printing it
    --frequent       Rank all projects by successful jump count
    --root <dir>      Set the directory for hop scan or legacy config
    --scope <scope>  Select personal, work or archive for this jump or list
    --set-default-scope <scope>
                     Save the default view scope for this Hop home (initially personal)
    --no-color        Disable ANSI color output
    -v, -V, --version Print version
    -h, --help        Print help

The project UI writes to stderr. List mode prints it without prompting for a
selection. Jump mode prints only the selected project path to stdout, so a
shell wrapper can safely cd into it. A target is a selector such as A1 or a
destination name such as hop. Target ~ prints the hop home directory.
Copy mode writes no stdout and copies the selected project path to the
clipboard. Frequent mode uses numeric positions instead of sector labels.",
        paint(color, BOLD, &title_case(APP_NAME)),
        paint(color, DIM, &format!("v{VERSION}")),
        paint(color, BLUE, "USAGE"),
        paint(color, BLUE, "COMMANDS"),
        paint(color, BLUE, "OPTIONS"),
    );
}

fn shell_binary_path() -> Result<PathBuf, String> {
    if let Some(binary) = env::var_os(SHELL_BINARY_ENV).filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(binary));
    }

    env::current_exe().map_err(|error| format!("Cannot locate current executable: {error}"))
}

fn print_shell_init(binary: &Path) {
    println!("{}", shell_init(binary));
}

fn shell_init(binary: &Path) -> String {
    if cfg!(windows) {
        powershell_init(binary)
    } else {
        bash_shell_init(binary)
    }
}

fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn powershell_init(binary: &Path) -> String {
    let binary_dir = binary.parent().unwrap_or_else(|| Path::new("."));
    let binary_dir = powershell_quote(&binary_dir.display().to_string());
    let binary = powershell_quote(&binary.display().to_string());
    format!(
        r#"# x-cli-hop PowerShell bridge
& {{
    $hopBinDir = {binary_dir}
    if (($env:Path -split ';') -notcontains $hopBinDir) {{
        $env:Path = "$hopBinDir;$env:Path"
    }}
}}
function global:hop {{
    $previousEncoding = [Console]::OutputEncoding
    try {{
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()
        $destination = & {binary} @args
        $hopStatus = $LASTEXITCODE
    }} finally {{
        [Console]::OutputEncoding = $previousEncoding
    }}
    if ($hopStatus -ne 0 -or [string]::IsNullOrEmpty($destination)) {{ return }}
    try {{
        Set-Location -LiteralPath $destination -ErrorAction Stop
    }} catch {{
        & {binary} --record-jump-failed --no-color
        Write-Error "hop: invalid destination: $destination"
        return
    }}
    & {binary} --record-jump $destination --no-color
}}"#,
    )
}

fn bash_shell_init(binary: &Path) -> String {
    let binary_dir = binary.parent().unwrap_or_else(|| Path::new("."));
    let binary = shell_quote(&binary.display().to_string());
    let binary_dir = shell_quote(&binary_dir.display().to_string());

    format!(
        r#"# x-cli-hop shell bridge
_hop_bin_dir={binary_dir}
case ":$PATH:" in
    *":$_hop_bin_dir:"*) ;;
    *) export PATH="$_hop_bin_dir:$PATH" ;;
esac
unset _hop_bin_dir

unalias j 2>/dev/null || true
unalias hop 2>/dev/null || true
if [ -n "${{ZSH_VERSION:-}}" ]; then
    unfunction j 2>/dev/null || true
    unfunction hop 2>/dev/null || true
else
    unset -f j 2>/dev/null || true
    unset -f hop 2>/dev/null || true
fi

function hop {{
    local destination
    local exit_status
    destination="$(command {binary} "$@")"
    exit_status=$?
    if [ "$exit_status" -ne 0 ]; then
        return "$exit_status"
    fi
    if [ -z "$destination" ]; then
        return 0
    fi
    if [ ! -d "$destination" ]; then
        printf '%s\n' "hop: invalid destination: $destination" >&2
        return 1
    fi
    builtin cd -- "$destination" || {{
        exit_status=$?
        command {binary} --record-jump-failed --no-color || true
        return "$exit_status"
    }}
    command {binary} --record-jump "$destination" --no-color || true
}}"#,
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn shell_activation_command() -> String {
    if cfg!(windows) {
        return env::current_exe().map_or_else(
            |_| "hop.exe --shell-init | Out-String | Invoke-Expression".to_owned(),
            |binary| {
                format!(
                    "& {} --shell-init | Out-String | Invoke-Expression",
                    powershell_quote(&binary.display().to_string())
                )
            },
        );
    }
    env::current_exe()
        .ok()
        .and_then(|binary| installation_home(&binary).map(|home| home.join("init.zsh")))
        .filter(|init| init.is_file())
        .or_else(|| {
            home_dir()
                .ok()
                .map(|home| cli_home_path(&home).join("init.zsh"))
        })
        .map_or_else(
            || ". \"$HOME/.hop/init.zsh\"".to_owned(),
            |init| format!(". {}", shell_quote(&init.display().to_string())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn drive_listing_handles_multiple_disks_and_rejects_non_drive_output() {
        assert_eq!(
            parse_local_drive_roots("D:\\\r\nC:\\\r\nd:\\\r\n").unwrap(),
            vec![PathBuf::from(r"C:\"), PathBuf::from(r"D:\")]
        );
        for output in ["", "\r\n", "warning", r"\\server\share", r"C:\Projects"] {
            assert!(parse_local_drive_roots(output).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn enumerates_ready_local_windows_disks() {
        let roots = local_drive_roots().expect("enumerate Windows disks");
        assert!(!roots.is_empty());
        assert!(roots.iter().all(|root| root.is_absolute() && root.is_dir()));
    }

    #[test]
    fn config_discovery_combines_roots_and_migrates_hidden_choices() {
        let root = env::temp_dir().join(format!(
            "hop-multi-root-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = root.join("first");
        let second = root.join("second");
        let first_project = first.join("hop");
        let second_project = second.join("another");
        fs::create_dir_all(first_project.join(".git")).unwrap();
        fs::create_dir_all(second_project.join(".git")).unwrap();
        let existing = ProjectConfig {
            version: 3,
            scan_root: Some(first.clone()),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: Vec::new(),
            projects: vec![hop::ProjectConfigEntry {
                path: first_project.clone(),
                active: false,
            }],
        };
        let projects =
            discover_config_projects(&[first.clone(), second, first.clone()], false, false)
                .unwrap();
        assert_eq!(projects, vec![first_project.clone(), second_project]);
        let merged = merge_project_config(Some(existing), first.clone(), projects);
        assert!(!configured_project_paths(&merged).contains(&first_project));
        assert!(discover_config_projects(&[first, root.join("missing")], false, false).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cli_home_shortcut_accepts_literal_and_shell_expanded_home() {
        let home = PathBuf::from("/home/alex");

        assert_eq!(
            cli_home_shortcut_path_for_home("~", &home),
            Some(PathBuf::from("/home/alex/.hop"))
        );
        assert_eq!(
            cli_home_shortcut_path_for_home("/home/alex", &home),
            Some(PathBuf::from("/home/alex/.hop"))
        );
        assert_eq!(cli_home_shortcut_path_for_home("A1", &home), None);
    }

    #[test]
    fn shell_init_removes_legacy_j_and_wraps_only_hop() {
        let init = bash_shell_init(Path::new("/opt/hop home/bin/hop"));

        assert!(init.contains("_hop_bin_dir='/opt/hop home/bin'"));
        assert!(init.contains("unalias j"));
        assert!(init.contains("unalias hop"));
        assert!(init.contains("unfunction j"));
        assert!(init.contains("unfunction hop"));
        assert!(init.contains("unset -f j"));
        assert!(init.contains("unset -f hop"));
        assert!(init.contains("function hop"));
        assert!(!init.contains("\nfunction j {"));
        assert!(!init.contains("_hop_dispatch"));
        assert!(!init.contains("for arg in"));
        assert!(init.contains("command '/opt/hop home/bin/hop' \"$@\""));
        assert!(init.contains("builtin cd -- \"$destination\""));
        assert!(init.contains(
            "command '/opt/hop home/bin/hop' --record-jump \"$destination\" --no-color || true"
        ));
        assert!(init.contains("return \"$exit_status\""));
        assert!(init.contains("invalid destination"));
    }

    #[test]
    fn shell_quote_handles_apostrophes() {
        assert_eq!(shell_quote("/tmp/alex's/hop"), "'/tmp/alex'\"'\"'s/hop'");
    }

    #[test]
    fn installation_home_supports_legacy_and_bin_layouts() {
        assert_eq!(
            installation_home(Path::new("/home/alex/.toolbelt/hop/hop")),
            Some(Path::new("/home/alex/.toolbelt/hop")),
        );
        assert_eq!(
            installation_home(Path::new("/home/alex/.toolbelt/hop/bin/hop")),
            Some(Path::new("/home/alex/.toolbelt/hop")),
        );
    }

    #[test]
    fn installs_shell_init_at_installation_home() {
        let root = temp_root("shell-init");
        let binary = root.join("bin/hop");
        fs::create_dir_all(binary.parent().expect("binary parent")).expect("create bin dir");

        install_shell_init(b"bridge\n", &binary).expect("install shell init");

        let init = root.join("init.zsh");
        assert_eq!(fs::read(&init).expect("read shell init"), b"bridge\n");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(&init)
                    .expect("shell init metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o644,
            );
        }

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reads_update_token_from_installation_home() {
        let root = temp_root("update-token");
        let binary = root.join("bin/hop");
        fs::create_dir_all(binary.parent().expect("binary parent")).expect("create bin dir");
        fs::write(root.join("gh-token"), "test-token\n").expect("write token");

        assert_eq!(
            read_update_token(&binary).expect("read update token"),
            Some("test-token".to_owned()),
        );

        let _ = fs::remove_dir_all(root);
    }

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time went backwards")
            .as_nanos();
        env::temp_dir().join(format!("hop-main-{name}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn parse_args_accepts_lowercase_direct_target() {
        let options = parse_args(["b1".to_owned()].into_iter()).expect("parse direct target");

        assert_eq!(options.command, Command::Jump);
        assert_eq!(options.target.as_deref(), Some("b1"));
    }

    #[test]
    fn parse_args_accepts_frequent_view_and_numeric_target() {
        let options = parse_args(["--frequent".to_owned(), "2".to_owned()].into_iter())
            .expect("parse frequent target");

        assert_eq!(options.command, Command::Jump);
        assert!(options.frequent);
        assert_eq!(options.target.as_deref(), Some("2"));
    }

    #[test]
    fn parse_args_accepts_non_interactive_list_views() {
        let options = parse_args(["list".to_owned()].into_iter()).expect("parse list");

        assert_eq!(options.command, Command::List);
        assert!(!options.frequent);
        assert_eq!(options.target, None);

        let options = parse_args(["list".to_owned(), "--frequent".to_owned()].into_iter())
            .expect("parse frequent list");

        assert_eq!(options.command, Command::List);
        assert!(options.frequent);
        assert_eq!(options.target, None);
    }

    #[test]
    fn parse_args_rejects_a_target_for_list() {
        let error = parse_args(["list".to_owned(), "A1".to_owned()].into_iter())
            .expect_err("list target should fail");

        assert_eq!(error, "unexpected argument: A1");
    }

    #[test]
    fn parse_args_accepts_internal_jump_recording() {
        let options = parse_args(
            [
                "--record-jump".to_owned(),
                "/work/hop".to_owned(),
                "--no-color".to_owned(),
            ]
            .into_iter(),
        )
        .expect("parse jump recording");

        assert_eq!(options.command, Command::RecordJump);
        assert_eq!(options.target.as_deref(), Some("/work/hop"));
        assert!(!options.color);
    }

    #[test]
    fn nested_sector_root_uses_zero_without_a_duplicate_parent_item() {
        let root = temp_root("nested-sector-root");
        let cluster = root.join("cluster");
        let child = cluster.join("web");
        let standalone = root.join("standalone");
        for path in [&cluster, &child, &standalone] {
            fs::create_dir_all(path.join(".git")).unwrap();
        }
        let config = hop::parse_project_config(&format!(
            "version = 4\n[[sections]]\nroot = {:?}\nitems = [\"cluster\", \"standalone\"]\n[[sections]]\nroot = {:?}\nitems = [\"web\"]\n",
            root.display().to_string(),
            cluster.display().to_string(),
        ))
        .unwrap();
        let sectors = configured_sectors(&root, &config);
        assert_eq!(sectors.len(), 2);
        assert_eq!(sectors[0].paths, vec![standalone.clone()]);
        assert_eq!(sectors[0].item_names, vec!["standalone"]);
        assert_eq!(sectors[1].paths, vec![child.clone()]);
        assert_eq!(
            path_for_choice(&sectors, parse_choice("B0").unwrap()),
            Ok(cluster.as_path())
        );
        assert_eq!(
            path_for_choice(&sectors, parse_choice("B1").unwrap()),
            Ok(child.as_path())
        );

        fs::remove_dir_all(child.join(".git")).unwrap();
        let sectors = configured_sectors(&root, &config);
        assert_eq!(sectors.len(), 1);
        assert_eq!(sectors[0].paths, vec![cluster.clone(), standalone]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sector_zero_selects_visible_root_after_empty_sections_are_hidden() {
        let root = temp_root("sector-root");
        let sector_root = root.join("work");
        let nested_project = sector_root.join("apps/project");
        fs::create_dir_all(nested_project.join(".git")).unwrap();
        let config = hop::parse_project_config(&format!(
            "version = 4\n[[sections]]\nroot = {:?}\nitems = [\"apps/project\"]\n[[sections]]\nroot = {:?}\nitems = []\n",
            sector_root.display().to_string(),
            root.join("empty").display().to_string(),
        ))
        .unwrap();
        let sectors = configured_sectors(&root, &config);
        // Empty sections do not occupy a selector label.
        assert_eq!(
            path_for_choice(&sectors, parse_choice("a0").unwrap()),
            Ok(sector_root.as_path())
        );
        assert_eq!(
            path_for_choice(&sectors, parse_choice("A1").unwrap()),
            Ok(nested_project.as_path())
        );
        assert_eq!(
            path_for_choice(&sectors, parse_choice("A2").unwrap()),
            Err("No such project")
        );
        assert_eq!(
            path_for_choice(&sectors, parse_choice("B0").unwrap()),
            Err("No such sector")
        );
        let discovered = group_projects(&root, vec![nested_project.clone()]);
        assert_eq!(
            path_for_choice(&discovered, parse_choice("A0").unwrap()),
            Ok(nested_project.parent().unwrap())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frequent_targets_are_numeric_positions() {
        let projects = vec![
            RankedProject {
                path: PathBuf::from("/work/favorite"),
                jumps: 8,
            },
            RankedProject {
                path: PathBuf::from("/work/other"),
                jumps: 2,
            },
        ];

        assert_eq!(
            frequent_path_for_target(&projects, "2"),
            Ok(Path::new("/work/other"))
        );
        assert_eq!(
            frequent_path_for_target(&projects, "A1"),
            Err("expected a positive project position, for example 1")
        );
        assert_eq!(
            frequent_path_for_target(&projects, "0"),
            Err("project position starts at 1")
        );
    }

    #[test]
    fn release_asset_names_cover_supported_platforms() {
        assert_eq!(
            release_asset_name_for("linux", "x86_64"),
            Some("hop-linux-x86_64.tar.gz")
        );
        assert_eq!(
            release_asset_name_for("linux", "aarch64"),
            Some("hop-linux-aarch64.tar.gz")
        );
        assert_eq!(
            release_asset_name_for("linux", "arm"),
            Some("hop-linux-armv7.tar.gz")
        );
        assert_eq!(
            release_asset_name_for("macos", "x86_64"),
            Some("hop-macos-x86_64.tar.gz")
        );
        assert_eq!(
            release_asset_name_for("macos", "aarch64"),
            Some("hop-macos-aarch64.tar.gz")
        );
        assert_eq!(release_asset_name_for("windows", "x86_64"), None);
    }
}
