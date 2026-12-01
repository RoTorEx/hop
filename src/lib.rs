use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "hop";
pub const CONFIG_DIR_NAME: &str = ".hop";
const LEGACY_CONFIG_DIR_NAME: &str = ".toolbelt/hop";
const INSTALL_MARKER: &str = ".hop-install";
pub const CONFIG_FILE_NAME: &str = "config.toml";
pub const HISTORY_FILE_NAME: &str = "history.toml";

const CONFIG_VERSION: u32 = 4;
pub const SCOPED_CONFIG_VERSION: u32 = 5;
const HISTORY_VERSION: u32 = 2;

const SKIP_DIRS: &[&str] = &[
    "construction_side",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "venv",
    ".venv",
    "__pycache__",
    ".tox",
    ".cache",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".gradle",
    ".m2",
    "Library",
    "Applications",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sector {
    pub label: String,
    pub jump_root: bool,
    pub root: PathBuf,
    pub name: String,
    pub above: String,
    pub paths: Vec<PathBuf>,
    pub item_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectConfig {
    pub version: u32,
    pub scan_root: Option<PathBuf>,
    pub scan_all_drives: bool,
    pub excluded: Vec<PathBuf>,
    pub sections: Vec<ProjectSection>,
    pub projects: Vec<ProjectConfigEntry>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Personal,
    Work,
    Archive,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Personal, Self::Work, Self::Archive];

    pub fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Work => "work",
            Self::Archive => "archive",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.name() == name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectSection {
    pub scope: Scope,
    pub jump_root: bool,
    pub root: PathBuf,
    pub items: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectConfigEntry {
    pub path: PathBuf,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpHistory {
    pub version: u32,
    pub projects: Vec<JumpHistoryEntry>,
}

impl Default for JumpHistory {
    fn default() -> Self {
        Self {
            version: HISTORY_VERSION,
            projects: Vec::new(),
        }
    }
}

/// One destination's lifetime count. `name` identifies the destination across
/// moves; `path` is its registered location, or the last known one once the
/// destination is no longer registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpHistoryEntry {
    pub name: String,
    pub path: PathBuf,
    pub jumps: u64,
}

/// Registered destination paths mapped to their history names.
pub type DestinationNames = BTreeMap<PathBuf, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedProject {
    pub path: PathBuf,
    pub jumps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectTreeDiff {
    pub unconfigured_projects: Vec<PathBuf>,
    pub stale_projects: Vec<PathBuf>,
}

impl ProjectTreeDiff {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.unconfigured_projects.is_empty() && self.stale_projects.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub sector_index: usize,
    /// None selects the sector root; Some selects a zero-based project index.
    pub project_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceParseError {
    Empty,
    MissingSector,
    MissingNumber,
    InvalidNumber,
    InvalidSector,
}

impl ChoiceParseError {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Empty => "empty input cancels",
            Self::MissingSector => "expected a sector label, for example A1",
            Self::MissingNumber => "expected a number after the sector label",
            Self::InvalidNumber => "expected a non-negative number after the sector label",
            Self::InvalidSector => "sector label is too large",
        }
    }
}

pub fn discover_projects(root: &Path) -> io::Result<Vec<PathBuf>> {
    discover_projects_with_progress(root, |_, _| {})
}

pub fn discover_projects_with_progress(
    root: &Path,
    mut progress: impl FnMut(usize, usize),
) -> io::Result<Vec<PathBuf>> {
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not a directory", root.display()),
        ));
    }

    let mut projects = Vec::new();
    let mut visited = 0;
    scan_dir(root, &mut projects, true, &mut visited, &mut progress)?;
    projects.sort();
    projects.dedup();
    Ok(projects)
}

#[must_use]
pub fn cli_home_path(home: &Path) -> PathBuf {
    let binary = std::env::current_exe().ok();
    resolve_cli_home(home, binary.as_deref())
}

fn resolve_cli_home(home: &Path, binary: Option<&Path>) -> PathBuf {
    let default_home = home.join(CONFIG_DIR_NAME);
    let legacy_home = home.join(LEGACY_CONFIG_DIR_NAME);

    if let Some(install_home) = binary.and_then(installation_home) {
        for conventional_home in [&default_home, &legacy_home] {
            if install_home == conventional_home
                || fs::canonicalize(conventional_home).is_ok_and(|path| path == install_home)
            {
                return conventional_home.to_path_buf();
            }
        }
        if install_home.join(INSTALL_MARKER).is_file() {
            return install_home.to_path_buf();
        }
    }

    if !default_home.exists() && legacy_home.is_dir() {
        legacy_home
    } else {
        default_home
    }
}

#[must_use]
pub fn installation_home(binary: &Path) -> Option<&Path> {
    let parent = binary.parent()?;
    if parent.file_name().is_some_and(|name| name == "bin") {
        parent.parent()
    } else {
        Some(parent)
    }
}

#[must_use]
pub fn config_path(home: &Path) -> PathBuf {
    cli_home_path(home).join(CONFIG_FILE_NAME)
}

#[must_use]
pub fn history_path(home: &Path) -> PathBuf {
    cli_home_path(home).join(HISTORY_FILE_NAME)
}

pub fn load_project_config(path: &Path) -> io::Result<ProjectConfig> {
    let contents = fs::read_to_string(path)?;
    parse_project_config(&contents)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))
}

pub fn routing_path(home: &Path) -> PathBuf {
    cli_home_path(home).join("routing")
}

pub fn load_routing(
    directory: &Path,
    settings: Option<ProjectConfig>,
) -> Result<ProjectConfig, String> {
    let mut config = ProjectConfig {
        version: SCOPED_CONFIG_VERSION,
        scan_root: None,
        scan_all_drives: false,
        excluded: Vec::new(),
        sections: Vec::new(),
        projects: Vec::new(),
    };
    if let Some(settings) = settings {
        config.scan_root = settings.scan_root;
        config.scan_all_drives = settings.scan_all_drives;
        config.excluded = settings.excluded;
    }

    for scope in Scope::ALL {
        let path = directory.join(format!("{}.toml", scope.name()));
        let mut routing = match load_project_config(&path) {
            Ok(routing) => routing,
            // Archive is optional so routing written for two scopes stays valid.
            Err(error) if scope == Scope::Archive && error.kind() == io::ErrorKind::NotFound => {
                continue;
            }
            Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
        };
        if routing.version != SCOPED_CONFIG_VERSION {
            return Err(format!(
                "{} requires version = {SCOPED_CONFIG_VERSION}",
                path.display()
            ));
        }
        if routing.scan_root.is_some() || routing.scan_all_drives || !routing.excluded.is_empty() {
            return Err(format!(
                "Put scan settings in config.toml, outside {}",
                path.display()
            ));
        }
        for section in &mut routing.sections {
            section.scope = scope;
        }
        config.sections.extend(routing.sections);
    }
    validate_scoped_sections(&config.sections)
        .map_err(|error| format!("Invalid routing in {}: {error}", directory.display()))?;
    Ok(config)
}

pub fn write_project_config(path: &Path, config: &ProjectConfig) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    fs::write(path, render_project_config(config))
}

pub fn load_default_scope(home: &Path) -> Result<Scope, String> {
    let path = cli_home_path(home).join("default-scope");
    match fs::read_to_string(&path) {
        Ok(contents) => Scope::from_name(contents.trim()).ok_or_else(|| {
            format!(
                "Invalid default scope in {}; set it with `hop --set-default-scope personal`.",
                path.display()
            )
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Scope::default()),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

pub fn write_default_scope(home: &Path, scope: Scope) -> io::Result<()> {
    let path = cli_home_path(home).join("default-scope");
    let contents = format!("{}\n", scope.name());
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "default-scope must be a regular file",
            ));
        }
        Ok(_) => {
            if fs::read(&path)? == contents.as_bytes() {
                return Ok(());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    write_local_state(&path, &contents)
}

pub fn load_jump_history(path: &Path) -> io::Result<JumpHistory> {
    let contents = fs::read_to_string(path)?;
    parse_jump_history(&contents)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))
}

pub fn write_jump_history(path: &Path, history: &JumpHistory) -> io::Result<()> {
    write_local_state(path, &render_jump_history(history))
}

fn write_local_state(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(HISTORY_FILE_NAME);
    let temporary = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    let result = (|| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn record_jump(path: &Path, names: &DestinationNames, project_path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Keep the lock inode separate from the history file, which writes replace.
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options.open(path.with_extension("lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;

    let mut history = match load_jump_history(path) {
        Ok(history) => name_jump_history(history, names),
        Err(error) if error.kind() == io::ErrorKind::NotFound => JumpHistory::default(),
        Err(error) => return Err(error),
    };

    let name = destination_name(names, project_path);
    if let Some(project) = history
        .projects
        .iter_mut()
        .find(|project| project.name == name)
    {
        project.jumps = project.jumps.saturating_add(1);
        project.path = project_path.to_path_buf();
    } else {
        history.projects.push(JumpHistoryEntry {
            name,
            path: project_path.to_path_buf(),
            jumps: 1,
        });
    }

    write_jump_history(path, &history)
}

/// Names every destination by its folder name. Destinations that share a
/// folder name get the shortest trailing path that tells them apart, such as
/// `company/api`. Names use `/` on every platform.
#[must_use]
pub fn destination_names(destinations: &[PathBuf]) -> DestinationNames {
    let mut names = DestinationNames::new();
    let mut pending = destinations.iter().collect::<BTreeSet<_>>();
    let mut depth = 1;
    while !pending.is_empty() {
        let mut by_suffix: BTreeMap<String, Vec<&PathBuf>> = BTreeMap::new();
        for path in pending {
            by_suffix
                .entry(path_suffix(path, depth))
                .or_default()
                .push(path);
        }
        pending = BTreeSet::new();
        for (suffix, paths) in by_suffix {
            let exhausted = paths
                .iter()
                .all(|path| normal_components(path).len() <= depth);
            if paths.len() == 1 || exhausted {
                for path in paths {
                    names.insert(path.clone(), suffix.clone());
                }
            } else {
                pending.extend(paths);
            }
        }
        depth += 1;
    }
    names
}

/// Resolves the history name for any path. A registered path uses its
/// registered name. Another path adopts the registered name that its trailing
/// folders spell, so a moved or retired checkout keeps counting toward the same
/// destination; otherwise it is named by its folder.
#[must_use]
pub fn destination_name(names: &DestinationNames, path: &Path) -> String {
    if let Some(name) = names.get(path) {
        return name.clone();
    }
    let registered = names.values().collect::<BTreeSet<_>>();
    (1..=normal_components(path).len())
        .map(|depth| path_suffix(path, depth))
        .find(|suffix| registered.contains(suffix))
        .unwrap_or_else(|| path_suffix(path, 1))
}

/// Finds a registered destination by its name, for `hop <name>`. The match is
/// exact; if nothing matches exactly, one case-insensitive match is accepted.
/// Text shaped like a selector (`A1`) is never a name, so selectors keep their
/// meaning whatever the projects are called.
#[must_use]
pub fn destination_for_name<'a>(names: &'a DestinationNames, target: &str) -> Option<&'a Path> {
    let target = target.trim();
    let letters = target.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let selector_shaped = !letters.is_empty()
        && letters.len() < target.len()
        && letters.chars().all(|ch| ch.is_ascii_alphabetic());
    if target.is_empty() || selector_shaped {
        return None;
    }
    if let Some((path, _)) = names.iter().find(|(_, name)| name.as_str() == target) {
        return Some(path);
    }
    let mut loose = names
        .iter()
        .filter(|(_, name)| name.eq_ignore_ascii_case(target));
    match (loose.next(), loose.next()) {
        (Some((path, _)), None) => Some(path),
        _ => None,
    }
}

/// Keys history by destination name. Version 1 entries, which carry only a
/// path, are named here and entries that resolve to one name are merged. An
/// entry whose path is registered under a new name follows that name, and a
/// registered destination always reports its registered path.
#[must_use]
pub fn name_jump_history(history: JumpHistory, names: &DestinationNames) -> JumpHistory {
    let mut merged: BTreeMap<String, JumpHistoryEntry> = BTreeMap::new();
    for mut entry in history.projects {
        if let Some(name) = names.get(&entry.path) {
            entry.name.clone_from(name);
        } else if entry.name.is_empty() {
            entry.name = destination_name(names, &entry.path);
        }
        match merged.entry(entry.name.clone()) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(entry);
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let kept = slot.get_mut();
                kept.jumps = kept.jumps.saturating_add(entry.jumps);
            }
        }
    }
    for (path, name) in names {
        if let Some(entry) = merged.get_mut(name) {
            entry.path.clone_from(path);
        }
    }
    JumpHistory {
        version: HISTORY_VERSION,
        projects: merged.into_values().collect(),
    }
}

fn normal_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

fn path_suffix(path: &Path, depth: usize) -> String {
    let parts = normal_components(path);
    if parts.is_empty() {
        return path.display().to_string();
    }
    parts[parts.len().saturating_sub(depth)..].join("/")
}

#[must_use]
pub fn rank_projects_by_jumps(
    projects: Vec<PathBuf>,
    names: &DestinationNames,
    history: &JumpHistory,
) -> Vec<RankedProject> {
    let jumps_by_name = history
        .projects
        .iter()
        .map(|project| (project.name.as_str(), project.jumps))
        .collect::<BTreeMap<_, _>>();
    let mut ranked = projects
        .into_iter()
        .map(|path| RankedProject {
            jumps: jumps_by_name
                .get(destination_name(names, &path).as_str())
                .copied()
                .unwrap_or(0),
            path,
        })
        .collect::<Vec<_>>();

    ranked.sort_by(|left, right| {
        right
            .jumps
            .cmp(&left.jumps)
            .then_with(|| compare_paths_alphanumeric(&left.path, &right.path))
    });
    ranked
}

#[must_use]
pub fn merge_project_config(
    existing: Option<ProjectConfig>,
    scan_root: PathBuf,
    discovered: Vec<PathBuf>,
) -> ProjectConfig {
    let mut active_by_path = BTreeMap::new();

    if let Some(existing) = existing {
        for project in existing.projects {
            active_by_path.insert(project.path, project.active);
        }
    }

    let mut projects = BTreeMap::new();
    for path in discovered {
        let active = active_by_path.get(&path).copied().unwrap_or(true);
        projects.insert(path, active);
    }

    let projects = sort_project_config_entries(
        projects
            .into_iter()
            .map(|(path, active)| ProjectConfigEntry { path, active })
            .collect(),
    );

    ProjectConfig {
        version: CONFIG_VERSION,
        scan_root: Some(scan_root),
        scan_all_drives: false,
        excluded: Vec::new(),
        sections: sections_from_paths(
            projects
                .iter()
                .filter(|project| project.active)
                .map(|project| project.path.clone())
                .collect(),
        ),
        projects: Vec::new(),
    }
}

/// Refresh sections by immediate project parent, retaining configured paths and
/// sorting all roots by their full paths.
#[must_use]
pub fn refresh_project_config(
    mut config: ProjectConfig,
    discovered: Vec<PathBuf>,
) -> ProjectConfig {
    let mut paths = configured_project_paths(&config)
        .into_iter()
        .collect::<BTreeSet<_>>();
    for path in discovered {
        if !config.excluded.contains(&path) {
            paths.insert(path);
        }
    }
    let mut grouped = sections_from_paths(paths.into_iter().collect())
        .into_iter()
        .map(|section| (section.root.clone(), section))
        .collect::<BTreeMap<_, _>>();
    let mut sections = Vec::new();
    for section in config.sections {
        if let Some(group) = grouped.remove(&section.root) {
            sections.push(group);
        } else if section.items.is_empty()
            && !sections
                .iter()
                .any(|existing| existing.root == section.root)
        {
            sections.push(section);
        }
    }
    sections.extend(grouped.into_values());
    sections.sort_by(|left, right| compare_paths_alphanumeric(&left.root, &right.root));
    config.sections = sections;
    config
}

#[must_use]
pub fn diff_project_config_tree(config: &ProjectConfig, discovered: &[PathBuf]) -> ProjectTreeDiff {
    let configured = configured_project_paths(config)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let discovered = discovered.iter().cloned().collect::<BTreeSet<_>>();

    let excluded = config.excluded.iter().cloned().collect::<BTreeSet<_>>();
    ProjectTreeDiff {
        unconfigured_projects: discovered
            .difference(&configured)
            .filter(|path| !excluded.contains(*path))
            .cloned()
            .collect(),
        stale_projects: configured.difference(&discovered).cloned().collect(),
    }
}

#[must_use]
pub fn active_project_paths(config: &ProjectConfig) -> Vec<PathBuf> {
    configured_project_paths(config)
        .into_iter()
        .filter(|path| path.join(".git").exists())
        .collect()
}

/// Every jump destination in the config, across scopes and regardless of
/// whether it currently exists, so history names do not depend on mounts.
#[must_use]
pub fn configured_destinations(config: &ProjectConfig) -> Vec<PathBuf> {
    if config.version == SCOPED_CONFIG_VERSION {
        return config
            .sections
            .iter()
            .flat_map(section_destinations)
            .collect();
    }
    let mut destinations = configured_project_paths(config);
    // Legacy sections expose their root through the implicit selector 0.
    destinations.extend(config.sections.iter().map(|section| section.root.clone()));
    destinations
}

#[must_use]
pub fn configured_project_paths(config: &ProjectConfig) -> Vec<PathBuf> {
    if !config.sections.is_empty() || config.version >= 4 {
        return sorted_sections(config)
            .into_iter()
            .flat_map(|section| {
                sorted_section_items(section)
                    .into_iter()
                    .map(|item| section.root.join(item))
            })
            .collect();
    }

    config
        .projects
        .iter()
        .filter(|project| project.active)
        .map(|project| project.path.clone())
        .collect()
}

#[must_use]
pub fn configured_sectors(scan_root: &Path, config: &ProjectConfig) -> Vec<Sector> {
    let mut sectors = sorted_sections(config)
        .into_iter()
        .map(|section| Sector {
            label: String::new(),
            jump_root: config.version < SCOPED_CONFIG_VERSION
                || section.jump_root && section.root.is_dir(),
            root: section.root.clone(),
            name: section
                .root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Misc")
                .to_owned(),
            above: section
                .root
                .parent()
                .map(|parent| display_relative_root(scan_root, parent))
                .unwrap_or_else(|| "/".to_owned()),
            paths: sorted_section_items(section)
                .into_iter()
                .map(|item| section.root.join(item))
                .filter(|path| path.join(".git").exists())
                .collect(),
            item_names: sorted_section_items(section)
                .into_iter()
                .filter(|item| section.root.join(item).join(".git").exists())
                .map(|item| item.display().to_string())
                .collect(),
        })
        .filter(|sector| {
            !sector.paths.is_empty() || config.version == SCOPED_CONFIG_VERSION && sector.jump_root
        })
        .collect::<Vec<_>>();
    if config.version == SCOPED_CONFIG_VERSION {
        return label_sectors(sectors);
    }
    let mut deepest_first = (0..sectors.len()).collect::<Vec<_>>();
    deepest_first.sort_by_key(|index| std::cmp::Reverse(sectors[*index].root.components().count()));
    let mut represented_roots = BTreeSet::new();
    for index in deepest_first {
        let sector = &mut sectors[index];
        let mut position = 0;
        sector.item_names.retain(|_| {
            let retain = !represented_roots.contains(&sector.paths[position]);
            position += 1;
            retain
        });
        sector
            .paths
            .retain(|path| !represented_roots.contains(path));
        if !sector.paths.is_empty() {
            represented_roots.insert(sector.root.clone());
        }
    }
    sectors.retain(|sector| !sector.paths.is_empty());
    label_sectors(sectors)
}

fn label_sectors(sectors: Vec<Sector>) -> Vec<Sector> {
    sectors
        .into_iter()
        .enumerate()
        .map(|(index, mut sector)| {
            sector.label = label_for_index(index);
            sector
        })
        .collect()
}

pub fn parse_project_config(contents: &str) -> Result<ProjectConfig, String> {
    let mut version = None;
    let mut scan_root = None;
    let mut scan_all_drives = false;
    let mut excluded = Vec::new();
    let mut sections = Vec::new();
    let mut projects = Vec::new();
    let mut current_section: Option<ProjectSectionDraft> = None;
    let mut current_project: Option<ProjectConfigEntryDraft> = None;

    for (line_number, logical_line) in project_config_logical_lines(contents)? {
        let line = logical_line.trim();
        if line.is_empty() {
            continue;
        }

        if line == "[[sections]]" {
            if let Some(section) = current_section.take() {
                finish_project_section(section, &mut sections, line_number)?;
            }
            if let Some(project) = current_project.take() {
                finish_project_config_entry(project, &mut projects, line_number)?;
            }
            current_section = Some(ProjectSectionDraft::default());
            continue;
        }

        if line == "[[projects]]" {
            if let Some(section) = current_section.take() {
                finish_project_section(section, &mut sections, line_number)?;
            }
            if let Some(project) = current_project.take() {
                finish_project_config_entry(project, &mut projects, line_number)?;
            }
            current_project = Some(ProjectConfigEntryDraft::default());
            continue;
        }

        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return Err(format!("line {line_number}: expected key = value"));
        };
        let key = raw_key.trim();
        let value = raw_value.trim();

        match (current_section.as_mut(), current_project.as_mut()) {
            (Some(section), None) => match key {
                "scope" => {
                    let name = parse_toml_string(value, line_number)?;
                    section.scope = Some(Scope::from_name(&name).ok_or_else(|| {
                        format!("line {line_number}: scope must be personal, work or archive")
                    })?);
                }
                "jump_root" => section.jump_root = Some(parse_toml_bool(value, line_number)?),
                "root" => {
                    section.root = Some(PathBuf::from(parse_toml_string(value, line_number)?))
                }
                "items" => {
                    section.items = Some(
                        parse_toml_string_array(value, line_number)?
                            .into_iter()
                            .map(PathBuf::from)
                            .collect(),
                    )
                }
                _ => return Err(format!("line {line_number}: unknown section key `{key}`")),
            },
            (None, Some(project)) => match key {
                "path" => {
                    project.path = Some(PathBuf::from(parse_toml_string(value, line_number)?))
                }
                "active" => project.active = Some(parse_toml_bool(value, line_number)?),
                _ => return Err(format!("line {line_number}: unknown project key `{key}`")),
            },
            (None, None) => match key {
                "version" => version = Some(parse_config_version(value, line_number)?),
                "scan_all_drives" => scan_all_drives = parse_toml_bool(value, line_number)?,
                "scan_root" => {
                    scan_root = Some(PathBuf::from(parse_toml_string(value, line_number)?))
                }
                "excluded" => {
                    excluded = parse_toml_string_array(value, line_number)?
                        .into_iter()
                        .map(PathBuf::from)
                        .collect()
                }
                _ => return Err(format!("line {line_number}: unknown config key `{key}`")),
            },
            (Some(_), Some(_)) => unreachable!("config parser has one active table"),
        }
    }

    if let Some(section) = current_section {
        finish_project_section(section, &mut sections, contents.lines().count() + 1)?;
    }
    if let Some(project) = current_project {
        finish_project_config_entry(project, &mut projects, contents.lines().count() + 1)?;
    }

    let version = version.unwrap_or(1);
    if !(1..=SCOPED_CONFIG_VERSION).contains(&version) {
        return Err(format!("unsupported config version {version}"));
    }

    if scan_all_drives && scan_root.is_some() {
        return Err("scan_all_drives and scan_root cannot be combined".to_owned());
    }
    if version >= 4 && !projects.is_empty() {
        return Err("config versions 4 and 5 use [[sections]], not [[projects]]".to_owned());
    }
    if version < 4 && !sections.is_empty() {
        return Err("[[sections]] require config version 4 or 5".to_owned());
    }
    if version < 4 && !excluded.is_empty() {
        return Err("excluded requires config version 4 or 5".to_owned());
    }
    if excluded.iter().any(|path: &PathBuf| !path.is_absolute()) {
        return Err("excluded paths must be absolute".to_owned());
    }

    if version == SCOPED_CONFIG_VERSION {
        validate_scoped_sections(&sections)?;
    } else if sections
        .iter()
        .any(|section| section.scope != Scope::Personal || section.jump_root)
    {
        return Err("scope and jump_root require config version = 5".to_owned());
    }

    Ok(ProjectConfig {
        version,
        scan_root,
        scan_all_drives,
        excluded,
        sections,
        projects,
    })
}

/// A landing path owns its subtree within one flat section.
fn validate_scoped_sections(sections: &[ProjectSection]) -> Result<(), String> {
    use std::path::Component;

    let mut roots = BTreeSet::new();
    let mut destinations: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for (index, section) in sections.iter().enumerate() {
        if !section.root.is_absolute()
            || section
                .root
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return Err(format!(
                "section root must be an absolute path without '..': {}",
                section.root.display()
            ));
        }
        if !roots.insert(&section.root) {
            return Err(format!(
                "duplicate section root: {}",
                section.root.display()
            ));
        }
        for path in section_destinations(section) {
            if path == section.root && !section.jump_root {
                return Err(format!(
                    "section item must be a relative descendant: {}",
                    path.display()
                ));
            }
            // Resolve aliases for destinations that currently exist. Keep the
            // configured path as a key too so absent paths still have ownership.
            let canonical = fs::canonicalize(&path).ok();
            for key in std::iter::once(&path).chain(canonical.as_ref().filter(|key| **key != path))
            {
                if destinations.insert(key.clone(), index).is_some() {
                    return Err(format!("duplicate jump destination: {}", path.display()));
                }
            }
        }
    }
    for (path, owner) in &destinations {
        if let Some(parent) = path.ancestors().skip(1).find(|ancestor| {
            destinations
                .get(*ancestor)
                .is_some_and(|other| other != owner)
        }) {
            return Err(format!(
                "jump destinations overlap across sections: {} and {}",
                parent.display(),
                path.display()
            ));
        }
    }
    Ok(())
}

pub fn section_destinations(section: &ProjectSection) -> impl Iterator<Item = PathBuf> + '_ {
    section
        .jump_root
        .then(|| section.root.clone())
        .into_iter()
        .chain(section.items.iter().map(|item| section.root.join(item)))
}

#[must_use]
pub fn render_project_config(config: &ProjectConfig) -> String {
    let mut output = String::from(
        "# hop project config\n# Every section lists exactly the projects shown by Hop.\n# Sections are sorted by full root path; items by relative path.\n\n",
    );
    let version = config.version.max(CONFIG_VERSION);
    output.push_str(&format!("version = {version}\n"));
    if config.scan_all_drives {
        output.push_str("scan_all_drives = true\n");
    }
    if let Some(scan_root) = &config.scan_root {
        output.push_str("scan_root = \"");
        push_toml_string(&mut output, &scan_root.display().to_string());
        output.push_str("\"\n");
    }
    if !config.excluded.is_empty() {
        output.push_str("excluded = [\n");
        for path in &config.excluded {
            output.push_str("  \"");
            push_toml_string(&mut output, &path.display().to_string());
            output.push_str("\",\n");
        }
        output.push_str("]\n");
    }

    for section in sorted_sections(config) {
        output.push_str("\n[[sections]]\nroot = \"");
        push_toml_string(&mut output, &section.root.display().to_string());
        output.push_str("\"\n");
        if version == SCOPED_CONFIG_VERSION {
            output.push_str(&format!("scope = \"{}\"\n", section.scope.name()));
            if section.jump_root {
                output.push_str("jump_root = true\n");
            }
        }
        output.push_str("items = [\n");
        for item in sorted_section_items(section) {
            output.push_str("  \"");
            push_toml_string(&mut output, &item.display().to_string());
            output.push_str("\",\n");
        }
        output.push_str("]\n");
    }

    output
}

pub fn parse_jump_history(contents: &str) -> Result<JumpHistory, String> {
    let mut version = None;
    let mut projects = Vec::new();
    let mut current_project: Option<JumpHistoryEntryDraft> = None;

    for (line_index, raw_line) in contents.lines().enumerate() {
        let line_number = line_index + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if line == "[[projects]]" {
            if let Some(project) = current_project.take() {
                finish_jump_history_entry(project, &mut projects, line_number)?;
            }
            current_project = Some(JumpHistoryEntryDraft::default());
            continue;
        }

        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return Err(format!("line {line_number}: expected key = value"));
        };
        let key = raw_key.trim();
        let value = raw_value.trim();

        match current_project.as_mut() {
            Some(project) => match key {
                "name" => project.name = Some(parse_toml_string(value, line_number)?),
                "path" => {
                    project.path = Some(PathBuf::from(parse_toml_string(value, line_number)?))
                }
                "jumps" => project.jumps = Some(parse_toml_u64(value, "jumps", line_number)?),
                _ => return Err(format!("line {line_number}: unknown history key `{key}`")),
            },
            None => match key {
                "version" => version = Some(parse_config_version(value, line_number)?),
                _ => return Err(format!("line {line_number}: unknown history key `{key}`")),
            },
        }
    }

    if let Some(project) = current_project {
        finish_jump_history_entry(project, &mut projects, contents.lines().count() + 1)?;
    }

    let version = version.unwrap_or(1);
    if !(1..=HISTORY_VERSION).contains(&version) {
        return Err(format!("unsupported history version {version}"));
    }
    if version == HISTORY_VERSION && projects.iter().any(|project| project.name.is_empty()) {
        return Err(format!(
            "history version {HISTORY_VERSION} requires a name for every entry"
        ));
    }

    Ok(JumpHistory { version, projects })
}

#[must_use]
pub fn render_jump_history(history: &JumpHistory) -> String {
    let mut output = String::from(
        "# hop local jump history\n# Updated automatically after successful directory changes.\n# Counts belong to the destination name; path is its current or last known location.\n\nversion = 2\n",
    );
    let mut projects = history.projects.iter().collect::<Vec<_>>();
    projects.sort_by(|left, right| compare_alphanumeric(&left.name, &right.name));

    for project in projects {
        output.push_str("\n[[projects]]\nname = \"");
        push_toml_string(&mut output, &project.name);
        output.push_str("\"\npath = \"");
        push_toml_string(&mut output, &project.path.display().to_string());
        output.push_str("\"\njumps = ");
        output.push_str(&project.jumps.to_string());
        output.push('\n');
    }

    output
}

pub fn group_projects(scan_root: &Path, projects: Vec<PathBuf>) -> Vec<Sector> {
    let mut grouped: BTreeMap<(String, String), Vec<PathBuf>> = BTreeMap::new();

    for project in projects {
        let parent = project.parent();
        let sector = parent
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("Misc")
            .to_owned();
        let above = parent
            .and_then(Path::parent)
            .map(|path| display_relative_root(scan_root, path))
            .unwrap_or_else(|| "/".to_owned());

        grouped.entry((above, sector)).or_default().push(project);
    }

    grouped
        .into_iter()
        .enumerate()
        .map(|(index, ((above, name), mut paths))| {
            paths.sort();
            Sector {
                label: label_for_index(index),
                jump_root: true,
                root: paths[0].parent().unwrap_or(scan_root).to_path_buf(),
                name,
                above,
                paths,
                item_names: Vec::new(),
            }
        })
        .collect()
}

fn sections_from_paths(projects: Vec<PathBuf>) -> Vec<ProjectSection> {
    let mut grouped: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for project in projects {
        let Some(root) = project.parent() else {
            continue;
        };
        let Some(item) = project.file_name() else {
            continue;
        };
        grouped
            .entry(root.to_path_buf())
            .or_default()
            .push(PathBuf::from(item));
    }
    let mut sections = grouped
        .into_iter()
        .map(|(root, mut items)| {
            items.sort_by(|left, right| compare_paths_alphanumeric(left, right));
            ProjectSection {
                root,
                items,
                ..ProjectSection::default()
            }
        })
        .collect::<Vec<_>>();
    sections.sort_by(|left, right| compare_paths_alphanumeric(&left.root, &right.root));
    sections
}

fn sorted_sections(config: &ProjectConfig) -> Vec<&ProjectSection> {
    let mut sections = config.sections.iter().collect::<Vec<_>>();
    sections.sort_by(|left, right| compare_paths_alphanumeric(&left.root, &right.root));
    sections
}

fn sorted_section_items(section: &ProjectSection) -> Vec<&PathBuf> {
    let mut items = section.items.iter().collect::<Vec<_>>();
    items.sort_by(|left, right| compare_paths_alphanumeric(left, right));
    items
}

pub fn parse_choice(input: &str) -> Result<Choice, ChoiceParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ChoiceParseError::Empty);
    }

    let split = trimmed
        .find(|ch: char| !ch.is_ascii_alphabetic())
        .unwrap_or(trimmed.len());
    if split == 0 {
        return Err(ChoiceParseError::MissingSector);
    }

    let label = &trimmed[..split];
    let number = trimmed[split..].trim();
    if number.is_empty() {
        return Err(ChoiceParseError::MissingNumber);
    }
    if !number.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(ChoiceParseError::InvalidNumber);
    }

    let project_number = number
        .parse::<usize>()
        .map_err(|_| ChoiceParseError::InvalidNumber)?;
    let sector_index = index_for_label(label).ok_or(ChoiceParseError::InvalidSector)?;

    Ok(Choice {
        sector_index,
        project_index: project_number.checked_sub(1),
    })
}

#[must_use]
pub fn label_for_index(mut index: usize) -> String {
    let mut bytes = Vec::new();

    loop {
        let remainder = index % 26;
        bytes.push(b'A' + remainder as u8);
        if index < 26 {
            break;
        }
        index = (index / 26) - 1;
    }

    bytes.reverse();
    String::from_utf8(bytes).expect("label is always ASCII")
}

fn index_for_label(label: &str) -> Option<usize> {
    let mut value = 0usize;

    for byte in label.bytes() {
        if !byte.is_ascii_alphabetic() {
            return None;
        }
        let letter = byte.to_ascii_uppercase() - b'A' + 1;
        value = value.checked_mul(26)?.checked_add(letter as usize)?;
    }

    value.checked_sub(1)
}

fn sort_project_config_entries(mut projects: Vec<ProjectConfigEntry>) -> Vec<ProjectConfigEntry> {
    projects.sort_by(|left, right| compare_paths_alphanumeric(&left.path, &right.path));
    projects
}

fn compare_paths_alphanumeric(left: &Path, right: &Path) -> Ordering {
    compare_alphanumeric(&left.display().to_string(), &right.display().to_string())
}

fn compare_alphanumeric(left: &str, right: &str) -> Ordering {
    let mut left_chars = left.char_indices().peekable();
    let mut right_chars = right.char_indices().peekable();

    while let (Some(&(_, left_ch)), Some(&(_, right_ch))) = (left_chars.peek(), right_chars.peek())
    {
        let ordering = if left_ch.is_ascii_digit() && right_ch.is_ascii_digit() {
            compare_digit_runs(&mut left_chars, &mut right_chars)
        } else {
            compare_text_chars(left_ch, right_ch)
        };

        if ordering != Ordering::Equal {
            return ordering;
        }

        if !left_ch.is_ascii_digit() || !right_ch.is_ascii_digit() {
            left_chars.next();
            right_chars.next();
        }
    }

    left_chars
        .peek()
        .is_some()
        .cmp(&right_chars.peek().is_some())
}

fn compare_digit_runs(
    left_chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    right_chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
) -> Ordering {
    let left_run = take_digit_run(left_chars);
    let right_run = take_digit_run(right_chars);
    let left_significant = left_run.trim_start_matches('0');
    let right_significant = right_run.trim_start_matches('0');
    let left_significant = if left_significant.is_empty() {
        "0"
    } else {
        left_significant
    };
    let right_significant = if right_significant.is_empty() {
        "0"
    } else {
        right_significant
    };

    left_significant
        .len()
        .cmp(&right_significant.len())
        .then_with(|| left_significant.cmp(right_significant))
        .then_with(|| left_run.len().cmp(&right_run.len()))
}

fn take_digit_run(chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>) -> String {
    let mut run = String::new();
    while let Some(&(_, ch)) = chars.peek() {
        if !ch.is_ascii_digit() {
            break;
        }
        run.push(ch);
        chars.next();
    }
    run
}

fn compare_text_chars(left: char, right: char) -> Ordering {
    left.to_ascii_lowercase()
        .cmp(&right.to_ascii_lowercase())
        .then_with(|| left.cmp(&right))
}

#[derive(Default)]
struct ProjectConfigEntryDraft {
    path: Option<PathBuf>,
    active: Option<bool>,
}

#[derive(Default)]
struct ProjectSectionDraft {
    scope: Option<Scope>,
    jump_root: Option<bool>,
    root: Option<PathBuf>,
    items: Option<Vec<PathBuf>>,
}

#[derive(Default)]
struct JumpHistoryEntryDraft {
    name: Option<String>,
    path: Option<PathBuf>,
    jumps: Option<u64>,
}

fn finish_project_config_entry(
    project: ProjectConfigEntryDraft,
    projects: &mut Vec<ProjectConfigEntry>,
    line_number: usize,
) -> Result<(), String> {
    let path = project
        .path
        .ok_or_else(|| format!("line {line_number}: project entry is missing path"))?;

    projects.push(ProjectConfigEntry {
        path,
        active: project.active.unwrap_or(true),
    });
    Ok(())
}

fn finish_project_section(
    section: ProjectSectionDraft,
    sections: &mut Vec<ProjectSection>,
    line_number: usize,
) -> Result<(), String> {
    let root = section
        .root
        .ok_or_else(|| format!("line {line_number}: section is missing root"))?;
    let items = section
        .items
        .ok_or_else(|| format!("line {line_number}: section is missing items"))?;
    for item in &items {
        if item.as_os_str().is_empty()
            || item.is_absolute()
            || item.components().any(|part| {
                matches!(
                    part,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            })
        {
            return Err(format!(
                "line {line_number}: section item must be a relative descendant: {}",
                item.display()
            ));
        }
    }
    sections.push(ProjectSection {
        root,
        items,
        scope: section.scope.unwrap_or_default(),
        jump_root: section.jump_root.unwrap_or(false),
    });
    Ok(())
}

fn finish_jump_history_entry(
    project: JumpHistoryEntryDraft,
    projects: &mut Vec<JumpHistoryEntry>,
    line_number: usize,
) -> Result<(), String> {
    let path = project
        .path
        .ok_or_else(|| format!("line {line_number}: history entry is missing path"))?;

    projects.push(JumpHistoryEntry {
        name: project.name.unwrap_or_default(),
        path,
        jumps: project.jumps.unwrap_or(0),
    });
    Ok(())
}

fn parse_config_version(value: &str, line_number: usize) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| format!("line {line_number}: version must be an integer"))
}

fn parse_toml_u64(value: &str, key: &str, line_number: usize) -> Result<u64, String> {
    value
        .parse::<u64>()
        .map_err(|_| format!("line {line_number}: {key} must be a non-negative integer"))
}

fn parse_toml_bool(value: &str, line_number: usize) -> Result<bool, String> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("line {line_number}: active must be true or false")),
    }
}

fn parse_toml_string(value: &str, line_number: usize) -> Result<String, String> {
    if !value.starts_with('"') || !value.ends_with('"') || value.len() < 2 {
        return Err(format!("line {line_number}: path must be a quoted string"));
    }

    let mut chars = value[1..value.len() - 1].chars();
    let mut output = String::new();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }

        let Some(escaped) = chars.next() else {
            return Err(format!("line {line_number}: unfinished escape sequence"));
        };

        match escaped {
            '"' => output.push('"'),
            '\\' => output.push('\\'),
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            'u' => output.push(parse_unicode_escape(&mut chars, 4, line_number)?),
            'U' => output.push(parse_unicode_escape(&mut chars, 8, line_number)?),
            _ => {
                return Err(format!(
                    "line {line_number}: unsupported escape `\\{escaped}`"
                ));
            }
        }
    }

    Ok(output)
}

fn parse_toml_string_array(value: &str, line_number: usize) -> Result<Vec<String>, String> {
    let value = value.trim();
    if !value.starts_with('[') || !value.ends_with(']') {
        return Err(format!(
            "line {line_number}: items must be an array of strings"
        ));
    }
    let mut items = Vec::new();
    let mut rest = value[1..value.len() - 1].trim();
    while !rest.is_empty() {
        if !rest.starts_with('"') {
            return Err(format!(
                "line {line_number}: items must contain quoted strings"
            ));
        }
        let mut escaped = false;
        let mut closing = None;
        for (index, ch) in rest[1..].char_indices() {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                closing = Some(index + 1);
                break;
            }
        }
        let closing = closing.ok_or_else(|| format!("line {line_number}: unterminated item"))?;
        items.push(parse_toml_string(&rest[..=closing], line_number)?);
        rest = rest[closing + 1..].trim_start();
        if rest.is_empty() {
            break;
        }
        let Some(after_comma) = rest.strip_prefix(',') else {
            return Err(format!("line {line_number}: expected comma between items"));
        };
        rest = after_comma.trim_start();
    }
    Ok(items)
}

fn project_config_logical_lines(contents: &str) -> Result<Vec<(usize, String)>, String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut start_line = 0;
    let mut array_depth = 0i32;

    for (index, raw_line) in contents.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_toml_comment(raw_line).trim();
        if current.is_empty() && line.is_empty() {
            continue;
        }
        if current.is_empty() {
            start_line = line_number;
        } else {
            current.push(' ');
        }
        current.push_str(line);
        array_depth += bracket_delta(line);
        if array_depth < 0 {
            return Err(format!("line {line_number}: unexpected closing bracket"));
        }
        if array_depth == 0 {
            lines.push((start_line, std::mem::take(&mut current)));
        }
    }
    if !current.is_empty() {
        return Err(format!("line {start_line}: unterminated array"));
    }
    Ok(lines)
}

fn bracket_delta(line: &str) -> i32 {
    let mut delta = 0;
    let mut in_string = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '[' {
            delta += 1;
        } else if ch == ']' {
            delta -= 1;
        }
    }
    delta
}

fn parse_unicode_escape(
    chars: &mut std::str::Chars<'_>,
    digits: usize,
    line_number: usize,
) -> Result<char, String> {
    let mut value = 0u32;

    for _ in 0..digits {
        let Some(ch) = chars.next() else {
            return Err(format!("line {line_number}: unfinished unicode escape"));
        };
        let Some(digit) = ch.to_digit(16) else {
            return Err(format!("line {line_number}: invalid unicode escape"));
        };
        value = (value << 4) + digit;
    }

    char::from_u32(value).ok_or_else(|| format!("line {line_number}: invalid unicode scalar"))
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;

    for (index, ch) in line.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }

            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '#' => return &line[..index],
            _ => {}
        }
    }

    line
}

fn push_toml_string(output: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch.is_control() => output.push_str(&format!("\\u{:04X}", ch as u32)),
            ch => output.push(ch),
        }
    }
}

fn scan_dir(
    root: &Path,
    out: &mut Vec<PathBuf>,
    is_root: bool,
    visited: &mut usize,
    progress: &mut impl FnMut(usize, usize),
) -> io::Result<()> {
    if root.join(".git").exists() {
        out.push(root.to_path_buf());
    }

    *visited += 1;
    progress(*visited, out.len());

    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if is_root => return Err(error),
        Err(_) => return Ok(()),
    };

    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }

        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if should_skip_dir(name) {
            continue;
        }

        scan_dir(&path, out, false, visited, progress)?;
    }

    Ok(())
}

fn should_skip_dir(name: &str) -> bool {
    name.starts_with('.')
        || SKIP_DIRS.iter().any(|skip| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case(skip)
            } else {
                name == *skip
            }
        })
        || (cfg!(windows) && is_windows_system_dir(name))
}

fn is_windows_system_dir(name: &str) -> bool {
    [
        "Windows",
        "Program Files",
        "Program Files (x86)",
        "ProgramData",
        "AppData",
        "$Recycle.Bin",
        "System Volume Information",
        "Recovery",
        "PerfLogs",
        "$Windows.~BT",
        "$Windows.~WS",
    ]
    .iter()
    .any(|skip| name.eq_ignore_ascii_case(skip))
}

fn display_relative_root(scan_root: &Path, path: &Path) -> String {
    let display = match path.strip_prefix(scan_root) {
        Ok(relative) if relative.as_os_str().is_empty() => "~".to_owned(),
        Ok(relative) => format!("~/{}", relative.display()),
        Err(_) => path.display().to_string(),
    };
    if display.ends_with('/') {
        display
    } else {
        format!("{display}/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_git_projects_and_skips_noise() {
        let root = temp_root("scan");
        let project = root.join("work/apps/hop");
        let nested = project.join("nested/component");
        let skipped = root.join("node_modules/package");
        let construction_side = root.join("construction_side/tool-cache/checkouts/package");
        let hidden = root.join(".config/project");

        fs::create_dir_all(project.join(".git")).expect("create project git dir");
        fs::create_dir_all(nested.join(".git")).expect("create nested git dir");
        fs::create_dir_all(skipped.join(".git")).expect("create skipped git dir");
        fs::create_dir_all(construction_side.join(".git"))
            .expect("create construction-side git dir");
        fs::create_dir_all(hidden.join(".git")).expect("create hidden git dir");

        let projects = discover_projects(&root).expect("scan projects");

        assert_eq!(projects, vec![project.clone(), nested]);
        assert_eq!(
            discover_projects(&project)
                .expect("scan project root")
                .len(),
            2
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn groups_projects_by_parent_sector() {
        let root = PathBuf::from("/home/alex");
        let projects = vec![
            root.join("work/apps/hop"),
            root.join("work/tools/runner"),
            root.join("labs/playground"),
        ];

        let sectors = group_projects(&root, projects);

        assert_eq!(sectors[0].label, "A");
        assert_eq!(sectors[0].name, "labs");
        assert_eq!(sectors[0].above, "~/");
        assert_eq!(sectors[1].label, "B");
        assert_eq!(sectors[1].name, "apps");
        assert_eq!(sectors[1].above, "~/work/");
        assert_eq!(sectors[2].label, "C");
        assert_eq!(sectors[2].name, "tools");
        assert_eq!(sectors[2].above, "~/work/");
    }

    #[test]
    fn labels_can_grow_past_z() {
        assert_eq!(label_for_index(0), "A");
        assert_eq!(label_for_index(25), "Z");
        assert_eq!(label_for_index(26), "AA");
        assert_eq!(label_for_index(27), "AB");
        assert_eq!(label_for_index(51), "AZ");
        assert_eq!(label_for_index(52), "BA");
    }

    #[test]
    fn parses_choice_labels_and_positions() {
        assert_eq!(
            parse_choice("a1"),
            Ok(Choice {
                sector_index: 0,
                project_index: Some(0)
            })
        );
        assert_eq!(
            parse_choice("AA 12"),
            Ok(Choice {
                sector_index: 26,
                project_index: Some(11)
            })
        );
        assert_eq!(parse_choice(""), Err(ChoiceParseError::Empty));
        assert_eq!(parse_choice("A"), Err(ChoiceParseError::MissingNumber));
        assert_eq!(parse_choice("1"), Err(ChoiceParseError::MissingSector));
        assert_eq!(
            parse_choice("aa 0"),
            Ok(Choice {
                sector_index: 26,
                project_index: None,
            })
        );
        assert_eq!(parse_choice("A-1"), Err(ChoiceParseError::InvalidNumber));
    }

    #[test]
    fn parses_and_renders_project_config() {
        let contents = r#"# hop project config
version = 4
scan_root = "/home/alex"

[[sections]]
root = "/home/alex/work"
items = [
  "deep/tools",
  "hop",
]
"#;

        let config = parse_project_config(contents).expect("parse config");

        assert_eq!(
            config,
            ProjectConfig {
                version: 4,
                scan_root: Some(PathBuf::from("/home/alex")),
                scan_all_drives: false,
                excluded: Vec::new(),
                sections: vec![ProjectSection {
                    root: PathBuf::from("/home/alex/work"),
                    items: vec![PathBuf::from("deep/tools"), PathBuf::from("hop")],
                    ..ProjectSection::default()
                }],
                projects: Vec::new(),
            }
        );

        let rendered = render_project_config(&config);
        let reparsed = parse_project_config(&rendered).expect("reparse rendered config");

        assert_eq!(
            reparsed,
            ProjectConfig {
                version: CONFIG_VERSION,
                ..config
            }
        );
    }

    #[test]
    fn all_drives_config_round_trips_and_rejects_ambiguous_scope() {
        let config = ProjectConfig {
            version: CONFIG_VERSION,
            scan_root: None,
            scan_all_drives: true,
            excluded: Vec::new(),
            sections: vec![ProjectSection {
                root: PathBuf::from(r"D:\Projects"),
                items: vec![PathBuf::from("hop")],
                ..ProjectSection::default()
            }],
            projects: Vec::new(),
        };
        assert_eq!(
            parse_project_config(&render_project_config(&config)).unwrap(),
            config
        );
        assert!(
            parse_project_config("version = 3\nscan_all_drives = true\nscan_root = \"/work\"\n")
                .is_err()
        );
        assert!(
            !parse_project_config("version = 2\nscan_root = \"/work\"\n")
                .unwrap()
                .scan_all_drives
        );
    }

    #[test]
    fn windows_system_folders_are_excluded_without_hiding_user_projects() {
        for name in [
            "WINDOWS",
            "program files",
            "AppData",
            "$Recycle.Bin",
            "System Volume Information",
        ] {
            assert!(is_windows_system_dir(name));
        }
        for name in ["Users", "Projects", "Work", "OneDrive"] {
            assert!(!is_windows_system_dir(name));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_scan_skips_system_folders_and_case_insensitive_build_outputs() {
        let root = temp_root("windows-exclusions");
        for directory in [
            "Windows",
            "Program Files",
            "AppData",
            "NODE_MODULES",
            "Users/alex/Projects",
        ] {
            fs::create_dir_all(root.join(directory).join("hop/.git")).unwrap();
        }
        assert_eq!(
            discover_projects(&root).unwrap(),
            vec![root.join("Users/alex/Projects/hop")]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parses_legacy_project_config_without_scan_root() {
        let contents = r#"version = 1

[[projects]]
path = "/home/alex/work/hop"
active = true
"#;

        let config = parse_project_config(contents).expect("parse legacy config");

        assert_eq!(config.version, 1);
        assert_eq!(config.scan_root, None);
        assert_eq!(
            config.projects,
            vec![ProjectConfigEntry {
                path: PathBuf::from("/home/alex/work/hop"),
                active: true,
            }]
        );
    }

    #[test]
    fn merging_project_config_preserves_manual_active_values_and_drops_missing_paths() {
        let existing = ProjectConfig {
            version: 1,
            scan_root: Some(PathBuf::from("/home/alex")),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: Vec::new(),
            projects: vec![
                ProjectConfigEntry {
                    path: PathBuf::from("/home/alex/work/hop"),
                    active: false,
                },
                ProjectConfigEntry {
                    path: PathBuf::from("/home/alex/old/project"),
                    active: true,
                },
            ],
        };
        let scan_root = PathBuf::from("/home/alex");
        let discovered = vec![
            PathBuf::from("/home/alex/work/hop"),
            PathBuf::from("/home/alex/work/new-project"),
        ];

        let merged = merge_project_config(Some(existing), scan_root.clone(), discovered);

        assert_eq!(merged.version, CONFIG_VERSION);
        assert_eq!(merged.scan_root, Some(scan_root));
        assert_eq!(
            merged.sections,
            vec![ProjectSection {
                root: PathBuf::from("/home/alex/work"),
                items: vec![PathBuf::from("new-project")],
                ..ProjectSection::default()
            }]
        );
        assert!(merged.projects.is_empty());
    }

    #[test]
    fn merging_project_config_sorts_projects_alphanumerically() {
        let existing = ProjectConfig {
            version: 1,
            scan_root: None,
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: Vec::new(),
            projects: vec![ProjectConfigEntry {
                path: PathBuf::from("/home/alex/work/project-10"),
                active: false,
            }],
        };
        let discovered = vec![
            PathBuf::from("/home/alex/work/project-2"),
            PathBuf::from("/home/alex/work/project-1"),
            PathBuf::from("/home/alex/work/project-10"),
        ];

        let merged = merge_project_config(Some(existing), PathBuf::from("/home/alex"), discovered);

        assert_eq!(
            merged.sections[0].items,
            vec![PathBuf::from("project-1"), PathBuf::from("project-2"),]
        );
    }

    #[test]
    fn render_project_config_sorts_items_by_full_path() {
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(PathBuf::from("/home/alex")),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: vec![ProjectSection {
                root: PathBuf::from("/home/alex/work"),
                items: vec![PathBuf::from("project-10"), PathBuf::from("project-2")],
                ..ProjectSection::default()
            }],
            projects: Vec::new(),
        };

        let rendered = render_project_config(&config);
        let project_2 = rendered.find("project-2").expect("project-2 rendered");
        let project_10 = rendered.find("project-10").expect("project-10 rendered");

        assert!(project_2 < project_10);
    }

    #[test]
    fn navigation_hides_unavailable_sections_and_restores_recovered_projects() {
        let root = temp_root("hidden-sections");
        let empty = root.join("area-1");
        let stale = root.join("area-2");
        let missing = root.join("area-3");
        let available = root.join("area-4");
        fs::create_dir_all(&empty).unwrap();
        fs::create_dir_all(stale.join("project")).unwrap();
        fs::create_dir_all(available.join("project/.git")).unwrap();
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(root.clone()),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: vec![
                ProjectSection {
                    root: empty,
                    items: Vec::new(),
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: stale.clone(),
                    items: vec![PathBuf::from("project")],
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: missing,
                    items: vec![PathBuf::from("project")],
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: available.clone(),
                    items: vec![PathBuf::from("gone"), PathBuf::from("project")],
                    ..ProjectSection::default()
                },
            ],
            projects: Vec::new(),
        };
        let refreshed = refresh_project_config(config, vec![available.join("project")]);
        let sectors = configured_sectors(&root, &refreshed);
        assert_eq!(sectors.len(), 1);
        assert_eq!(sectors[0].label, "A");
        assert_eq!(sectors[0].root, available);
        assert_eq!(sectors[0].paths, vec![available.join("project")]);
        assert_eq!(sectors[0].item_names, vec!["project"]);
        assert!(configured_project_paths(&refreshed).contains(&stale.join("project")));

        fs::create_dir_all(stale.join("project/.git")).unwrap();
        let sectors = configured_sectors(&root, &refreshed);
        assert_eq!(sectors.len(), 2);
        assert_eq!(sectors[0].label, "A");
        assert_eq!(sectors[0].root, stale);
        assert_eq!(sectors[1].label, "B");
        assert_eq!(sectors[1].root, available);

        fs::remove_dir_all(stale.join("project/.git")).unwrap();
        fs::remove_dir_all(available.join("project/.git")).unwrap();
        assert!(configured_sectors(&root, &refreshed).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn config_and_navigation_sort_full_roots_and_nested_relative_items() {
        let root = temp_root("two-level-sort");
        let first = root.join("area-2/Z");
        let last = root.join("area-10/A");
        let items = vec![
            PathBuf::from("nested-10/project-1"),
            PathBuf::from("nested-2/project-10"),
            PathBuf::from("nested-2/project-2"),
        ];
        for item in &items {
            fs::create_dir_all(first.join(item).join(".git")).unwrap();
        }
        fs::create_dir_all(last.join("project/.git")).unwrap();
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(root.clone()),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: vec![
                ProjectSection {
                    root: last.clone(),
                    items: vec![PathBuf::from("project")],
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: first.clone(),
                    items,
                    ..ProjectSection::default()
                },
            ],
            projects: Vec::new(),
        };
        let rendered = parse_project_config(&render_project_config(&config)).unwrap();
        assert_eq!(rendered.sections[0].root, first);
        assert_eq!(rendered.sections[1].root, last);
        let ordered = vec![
            PathBuf::from("nested-2/project-2"),
            PathBuf::from("nested-2/project-10"),
            PathBuf::from("nested-10/project-1"),
        ];
        assert_eq!(rendered.sections[0].items, ordered);
        let sectors = configured_sectors(&root, &config);
        assert_eq!(sectors[0].label, "A");
        assert_eq!(sectors[0].name, "Z");
        assert_eq!(sectors[1].name, "A");
        assert_eq!(
            sectors[0].paths,
            ordered
                .iter()
                .map(|item| first.join(item))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            configured_project_paths(&config),
            sectors
                .iter()
                .flat_map(|sector| sector.paths.clone())
                .collect::<Vec<_>>()
        );
        let generated = merge_project_config(
            None,
            root.clone(),
            vec![last.join("project"), first.join("project")],
        );
        assert_eq!(
            generated
                .sections
                .iter()
                .map(|s| &s.root)
                .collect::<Vec<_>>(),
            vec![&first, &last]
        );
        let refreshed = refresh_project_config(generated, vec![root.join("area-1/new/project")]);
        assert_eq!(refreshed.sections[0].root, root.join("area-1/new"));
        assert_eq!(
            refresh_project_config(refreshed.clone(), Vec::new()),
            refreshed
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_project_paths_ignores_disabled_and_missing_projects() {
        let root = temp_root("active-config");
        let active = root.join("active-project");
        let inactive = root.join("inactive-project");
        let missing = root.join("missing-project");
        fs::create_dir_all(active.join(".git")).expect("create active project");
        fs::create_dir_all(inactive.join(".git")).expect("create inactive project");

        let config = ProjectConfig {
            version: 1,
            scan_root: None,
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: Vec::new(),
            projects: vec![
                ProjectConfigEntry {
                    path: active.clone(),
                    active: true,
                },
                ProjectConfigEntry {
                    path: inactive,
                    active: false,
                },
                ProjectConfigEntry {
                    path: missing,
                    active: true,
                },
            ],
        };

        assert_eq!(active_project_paths(&config), vec![active]);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn diffs_project_config_against_discovered_tree() {
        let configured = PathBuf::from("/home/alex/work/configured");
        let stale = PathBuf::from("/home/alex/work/stale");
        let unconfigured = PathBuf::from("/home/alex/work/unconfigured");
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(PathBuf::from("/home/alex")),
            scan_all_drives: false,
            excluded: Vec::new(),
            sections: vec![ProjectSection {
                root: PathBuf::from("/home/alex/work"),
                items: vec![PathBuf::from("configured"), PathBuf::from("stale")],
                ..ProjectSection::default()
            }],
            projects: Vec::new(),
        };
        let discovered = vec![configured, unconfigured.clone()];

        let diff = diff_project_config_tree(&config, &discovered);

        assert_eq!(diff.unconfigured_projects, vec![unconfigured]);
        assert_eq!(diff.stale_projects, vec![stale]);
        assert!(!diff.is_empty());
    }

    #[test]
    fn refreshing_explicit_config_adds_new_projects_and_preserves_existing_choices() {
        let root = PathBuf::from("/home/alex");
        let work = root.join("work");
        let other = root.join("other");
        let configured = work.join("old");
        let hidden = work.join("hidden");
        let new = work.join("new");
        let nested = work.join("nested/project");
        let another = other.join("project");
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(root),
            scan_all_drives: false,
            excluded: vec![hidden.clone()],
            sections: vec![ProjectSection {
                root: work.clone(),
                items: vec![PathBuf::from("old"), PathBuf::from("nested/project")],
                ..ProjectSection::default()
            }],
            projects: Vec::new(),
        };
        let discovered = vec![
            configured.clone(),
            hidden.clone(),
            new.clone(),
            nested.clone(),
            another.clone(),
        ];

        let refreshed = refresh_project_config(config, discovered.clone());
        assert_eq!(refreshed.sections.len(), 3);
        assert_eq!(refreshed.sections[0].root, other);
        assert_eq!(refreshed.sections[0].items, vec![PathBuf::from("project")]);
        assert_eq!(refreshed.sections[1].root, work.clone());
        assert_eq!(
            refreshed.sections[1].items,
            vec![PathBuf::from("new"), PathBuf::from("old")]
        );
        assert_eq!(refreshed.sections[2].root, work.join("nested"));
        assert_eq!(refreshed.sections[2].items, vec![PathBuf::from("project")]);
        assert!(!configured_project_paths(&refreshed).contains(&hidden));
        assert_eq!(
            refresh_project_config(refreshed.clone(), discovered),
            refreshed
        );
        assert!(
            diff_project_config_tree(&refreshed, &[configured, hidden, new, nested, another])
                .is_empty()
        );
    }

    #[test]
    fn refresh_regroups_existing_nested_paths_and_preserves_unavailable_projects() {
        let root = temp_root("regroup");
        let dev = root.join("dev");
        let aveni = dev.join("work/Aveni");
        let cli = dev.join("personal/cli");
        let existing = aveni.join("first");
        let missing = aveni.join("offline");
        let new = aveni.join("second");
        let hidden = aveni.join("hidden");
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(root),
            scan_all_drives: false,
            excluded: vec![hidden.clone()],
            sections: vec![
                ProjectSection {
                    root: dev.clone(),
                    items: vec![
                        PathBuf::from("work/Aveni/first"),
                        PathBuf::from("work/Aveni/offline"),
                    ],
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: cli.clone(),
                    items: vec![PathBuf::from("hop")],
                    ..ProjectSection::default()
                },
                ProjectSection {
                    root: aveni.clone(),
                    items: vec![PathBuf::from("first")],
                    ..ProjectSection::default()
                },
            ],
            projects: Vec::new(),
        };
        let discovered = vec![existing.clone(), new.clone(), hidden];
        let refreshed = refresh_project_config(config, discovered.clone());
        assert_eq!(
            refreshed
                .sections
                .iter()
                .map(|s| &s.root)
                .collect::<Vec<_>>(),
            vec![&cli, &aveni]
        );
        assert_eq!(
            refreshed.sections[1].items,
            vec![
                PathBuf::from("first"),
                PathBuf::from("offline"),
                PathBuf::from("second")
            ]
        );
        assert_eq!(
            configured_project_paths(&refreshed)
                .into_iter()
                .collect::<BTreeSet<_>>(),
            [existing, missing, new, cli.join("hop")]
                .into_iter()
                .collect()
        );
        assert_eq!(
            refresh_project_config(refreshed.clone(), discovered),
            refreshed
        );
    }

    #[test]
    fn excluded_projects_round_trip_and_require_absolute_paths() {
        let absolute = if cfg!(windows) {
            PathBuf::from(r"C:\Users\alex\hidden")
        } else {
            PathBuf::from("/home/alex/hidden")
        };
        let config = ProjectConfig {
            version: 4,
            scan_root: Some(PathBuf::from("/home/alex")),
            scan_all_drives: false,
            excluded: vec![absolute],
            sections: Vec::new(),
            projects: Vec::new(),
        };
        assert_eq!(
            parse_project_config(&render_project_config(&config)).unwrap(),
            config
        );
        assert!(parse_project_config("version = 4\nexcluded = [\"relative/path\"]\n").is_err());
    }

    #[test]
    fn section_items_are_required_and_must_stay_below_root() {
        assert!(
            parse_project_config("version = 4\n[[sections]]\nroot = \"/home/alex/work\"\n")
                .is_err()
        );
        assert!(
            parse_project_config(
                "version = 4\n[[sections]]\nroot = \"/home/alex/work\"\nitems = [\"../other\"]\n"
            )
            .is_err()
        );
        assert!(
            parse_project_config(
                "version = 4\n[[sections]]\nroot = \"/home/alex/work\"\nitems = [\"/tmp/other\"]\n"
            )
            .is_err()
        );
    }

    #[test]
    fn jump_history_round_trips_and_sorts_names() {
        let history = JumpHistory {
            version: 2,
            projects: vec![
                JumpHistoryEntry {
                    name: "project-2".to_owned(),
                    path: PathBuf::from("/home/alex/work/project-2"),
                    jumps: 7,
                },
                JumpHistoryEntry {
                    name: "project-10".to_owned(),
                    path: PathBuf::from("/home/alex/work/project-10"),
                    jumps: 3,
                },
            ],
        };

        let rendered = render_jump_history(&history);
        let project_2 = rendered.find("project-2").expect("project-2 rendered");
        let project_10 = rendered.find("project-10").expect("project-10 rendered");

        assert!(project_2 < project_10);
        assert_eq!(parse_jump_history(&rendered), Ok(history));
    }

    #[test]
    fn recording_jumps_increments_existing_counts() {
        let root = temp_root("jump-history");
        let path = root.join("history.toml");
        let project = PathBuf::from("/home/alex/work/hop");

        let names = DestinationNames::new();
        record_jump(&path, &names, &project).expect("record first jump");
        record_jump(&path, &names, &project).expect("record second jump");

        assert_eq!(
            load_jump_history(&path).expect("load history"),
            JumpHistory {
                version: 2,
                projects: vec![JumpHistoryEntry {
                    name: "hop".to_owned(),
                    path: project,
                    jumps: 2,
                }],
            }
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(&path)
                    .expect("history metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600,
            );
        }

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recording_jumps_saturates_at_the_maximum_count() {
        let root = temp_root("saturated-history");
        let path = root.join("history.toml");
        let project = PathBuf::from("/home/alex/work/hop");
        write_jump_history(
            &path,
            &JumpHistory {
                version: 2,
                projects: vec![JumpHistoryEntry {
                    name: "hop".to_owned(),
                    path: project.clone(),
                    jumps: u64::MAX,
                }],
            },
        )
        .expect("write saturated history");

        record_jump(&path, &DestinationNames::new(), &project).expect("record saturated jump");

        assert_eq!(
            load_jump_history(&path)
                .expect("load saturated history")
                .projects[0]
                .jumps,
            u64::MAX
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn ranks_projects_by_jump_count_then_alphanumeric_path() {
        let projects = vec![
            PathBuf::from("/work/project-10"),
            PathBuf::from("/work/favorite"),
            PathBuf::from("/work/project-2"),
        ];
        let history = JumpHistory {
            version: 2,
            projects: vec![JumpHistoryEntry {
                name: "favorite".to_owned(),
                // The count follows the name after the project moved.
                path: PathBuf::from("/old/favorite"),
                jumps: 4,
            }],
        };

        let ranked =
            rank_projects_by_jumps(projects.clone(), &destination_names(&projects), &history);

        assert_eq!(
            ranked,
            vec![
                RankedProject {
                    path: PathBuf::from("/work/favorite"),
                    jumps: 4,
                },
                RankedProject {
                    path: PathBuf::from("/work/project-2"),
                    jumps: 0,
                },
                RankedProject {
                    path: PathBuf::from("/work/project-10"),
                    jumps: 0,
                },
            ]
        );
    }

    #[test]
    fn destinations_sharing_a_folder_name_get_the_shortest_distinct_name() {
        let paths = [
            "/dev/tools/hop",
            "/dev/corporate/one/api",
            "/dev/corporate/two/api",
            "/dev/corporate/one",
        ]
        .map(PathBuf::from);
        let names = destination_names(&paths);

        assert_eq!(names[&paths[0]], "hop");
        assert_eq!(names[&paths[1]], "one/api");
        assert_eq!(names[&paths[2]], "two/api");
        assert_eq!(names[&paths[3]], "one");
        // A retired checkout counts toward the destination its folders spell.
        assert_eq!(
            destination_name(&names, Path::new("/old/layout/two/api")),
            "two/api"
        );
        assert_eq!(destination_name(&names, Path::new("/old/cli/hop")), "hop");
        assert_eq!(destination_name(&names, Path::new("/old/gone")), "gone");

        assert_eq!(
            destination_for_name(&names, "two/api"),
            Some(paths[2].as_path())
        );
        assert_eq!(
            destination_for_name(&names, "HOP"),
            Some(paths[0].as_path())
        );
        // A bare folder name shared by two destinations names neither.
        assert_eq!(destination_for_name(&names, "api"), None);
        assert_eq!(destination_for_name(&names, "missing"), None);
        // Selector-shaped text stays a selector even when a project has that name.
        let shadow = destination_names(&[PathBuf::from("/dev/a1")]);
        assert_eq!(destination_for_name(&shadow, "a1"), None);
    }

    #[test]
    fn path_keyed_history_is_named_and_merged_across_moves() {
        let current = PathBuf::from("/dev/tools/hop");
        let names = destination_names(std::slice::from_ref(&current));
        let legacy = parse_jump_history(
            "version = 1\n\n[[projects]]\npath = \"/old/cli/hop\"\njumps = 4\n\n[[projects]]\npath = \"/older/hop\"\njumps = 5\n\n[[projects]]\npath = \"/old/retired\"\njumps = 2\n",
        )
        .expect("version 1 history");

        let named = name_jump_history(legacy, &names);

        assert_eq!(
            named,
            JumpHistory {
                version: 2,
                projects: vec![
                    JumpHistoryEntry {
                        name: "hop".to_owned(),
                        path: current.clone(),
                        jumps: 9,
                    },
                    JumpHistoryEntry {
                        name: "retired".to_owned(),
                        path: PathBuf::from("/old/retired"),
                        jumps: 2,
                    },
                ],
            }
        );
        assert_eq!(
            parse_jump_history(&render_jump_history(&named)),
            Ok(named.clone())
        );

        // A second destination with the same folder name renames the first;
        // its count follows through the recorded path.
        let twin = PathBuf::from("/dev/other/hop");
        let renamed = name_jump_history(named, &destination_names(&[current, twin]));
        let followed = renamed
            .projects
            .iter()
            .find(|entry| entry.name == "tools/hop")
            .expect("renamed entry");
        assert_eq!(followed.jumps, 9);
        assert!(parse_jump_history("version = 2\n[[projects]]\npath = \"/a\"\n").is_err());
    }

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time went backwards")
            .as_nanos();
        std::env::temp_dir().join(format!("hop-{name}-{}-{nanos}", std::process::id()))
    }
}
