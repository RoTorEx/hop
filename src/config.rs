use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use crate::registry::Scope;

pub const VERSION: u32 = 6;
const SPLIT_ROUTING_HELP: &str =
    "Found split routing files. Run `hop migrate` to preview a version 6 config.";
const EXAMPLE_SECTION: &str = r#"# Uncomment and edit this section to register your projects.
# Use an absolute root and project paths relative to it.
# [[sections]]
# root = "/absolute/path/to/projects"
# scope = "personal"
# items = ["project", { path = "starred-project", is_starred = true }]
"#;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scan_all_drives: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    #[serde(default)]
    pub scope: Scope,
    pub root: PathBuf,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub jump_root: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_archived: bool,
    #[serde(
        default,
        rename = "is_starred",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub is_favourite: bool,
    pub items: Vec<Item>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Item {
    Path(PathBuf),
    Record(ItemRecord),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRecord {
    path: PathBuf,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_archived: bool,
    #[serde(
        default,
        rename = "is_starred",
        skip_serializing_if = "std::ops::Not::not"
    )]
    is_favourite: bool,
}

impl Item {
    fn path(&self) -> &Path {
        match self {
            Self::Path(path) => path,
            Self::Record(record) => &record.path,
        }
    }
}

pub(crate) struct Destination {
    pub path: PathBuf,
    pub jump_root: bool,
    pub is_archived: bool,
    pub is_favourite: bool,
}

impl Section {
    pub(crate) fn destinations(&self) -> impl Iterator<Item = Destination> + '_ {
        self.jump_root
            .then(|| Destination {
                path: self.root.clone(),
                jump_root: true,
                is_archived: self.is_archived,
                is_favourite: self.is_favourite,
            })
            .into_iter()
            .chain(self.items.iter().map(|item| Destination {
                path: self.root.join(item.path()),
                jump_root: false,
                is_archived: matches!(item, Item::Record(record) if record.is_archived),
                is_favourite: matches!(item, Item::Record(record) if record.is_favourite),
            }))
    }
}

impl Config {
    pub fn load(home: &Path) -> Result<Self, String> {
        Self::optional(home)?.ok_or_else(|| {
            format!(
                "Run `hop init` to create an example at {}.",
                home.join("config.toml").display()
            )
        })
    }

    pub fn optional(home: &Path) -> Result<Option<Self>, String> {
        let path = home.join("config.toml");
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text)
                .map(Some)
                .map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound && home.join("routing").is_dir() => {
                Err(SPLIT_ROUTING_HELP.into())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|e| format!("{e}"))?;
        if config.version != VERSION {
            return Err(format!(
                "Unsupported config version {}. Use version 6. Run `hop migrate` for version 5 routing.",
                config.version
            ));
        }
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), String> {
        if self.scan_all_drives && self.scan_root.is_some() {
            return Err("scan_all_drives and scan_root cannot be combined".into());
        }
        for path in &self.excluded {
            if !absolute(path) {
                return Err(format!(
                    "Excluded paths must be absolute without '..': {}",
                    path.display()
                ));
            }
        }
        let mut roots = BTreeSet::new();
        let mut owners = BTreeMap::new();
        for (i, section) in self.sections.iter().enumerate() {
            if !absolute(&section.root) {
                return Err(format!(
                    "Section root must be absolute without '..': {}",
                    section.root.display()
                ));
            }
            if !roots.insert(identity(&section.root)) {
                return Err(format!(
                    "duplicate section root: {}",
                    section.root.display()
                ));
            }
            if !section.jump_root && (section.is_archived || section.is_favourite) {
                return Err(format!(
                    "Section root flags require jump_root = true: {}",
                    section.root.display()
                ));
            }
            for item in section.items.iter().map(Item::path) {
                if !item.components().any(|c| matches!(c, Component::Normal(_)))
                    || !item
                        .components()
                        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err(format!(
                        "Section item must be a relative descendant without '..': {}",
                        item.display()
                    ));
                }
            }
            for destination in section.destinations() {
                let path = destination.path;
                let resolved = identity(&path);
                for key in std::iter::once(&path).chain(Some(&resolved).filter(|&p| p != &path)) {
                    if owners.insert(key.clone(), i).is_some() {
                        return Err(format!("duplicate jump destination: {}", path.display()));
                    }
                }
            }
        }
        for (path, section) in &owners {
            if let Some(parent) = path
                .ancestors()
                .skip(1)
                .find(|p| owners.get(*p).is_some_and(|s| s != section))
            {
                return Err(format!(
                    "jump destinations overlap across sections: {} and {}",
                    parent.display(),
                    path.display()
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn create_example(home: &Path) -> io::Result<bool> {
    let path = home.join("config.toml");
    match fs::symlink_metadata(&path) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if home.join("routing").is_dir() {
        return Err(io::Error::other(SPLIT_ROUTING_HELP));
    }

    fs::create_dir_all(home)?;
    let mut temporary = tempfile::NamedTempFile::new_in(home)?;
    write!(temporary, "version = {VERSION}\n\n{EXAMPLE_SECTION}")?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error),
    }
}

fn absolute(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
}

/// Resolve the existing prefix, including when a configured child is offline.
pub(crate) fn identity(path: &Path) -> PathBuf {
    for parent in path.ancestors() {
        if let Ok(resolved) = fs::canonicalize(parent) {
            return resolved.join(path.strip_prefix(parent).expect("ancestor of path"));
        }
    }
    path.to_owned()
}

/// Return a complete preview. This function never opens an input for writing.
pub fn migrate(home: &Path) -> Result<String, String> {
    let path = home.join("config.toml");
    let routing = home.join("routing");
    let mut config = match fs::read_to_string(&path) {
        Ok(text) => {
            // With split v5 routing the old reader only consulted these shared settings.
            // Legacy section or project lists in this file were inactive.
            #[derive(Deserialize)]
            struct Settings {
                version: Option<u32>,
                scan_root: Option<PathBuf>,
                #[serde(default)]
                scan_all_drives: bool,
                #[serde(default)]
                excluded: Vec<PathBuf>,
            }
            let settings: Settings =
                toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            if !routing.is_dir() {
                let mut single: Config =
                    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                if single.version != 5 {
                    return Err(
                        "Migration requires version 5 routing or a single version 5 config.".into(),
                    );
                }
                single.version = VERSION;
                single.validate()?;
                return toml::to_string(&single).map_err(|e| e.to_string());
            }
            if !(1..=5).contains(&settings.version.unwrap_or(1)) {
                return Err(format!(
                    "Expected pre-migration settings in {}",
                    path.display()
                ));
            }
            Config {
                version: VERSION,
                scan_root: settings.scan_root,
                scan_all_drives: settings.scan_all_drives,
                excluded: settings.excluded,
                sections: vec![],
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Config {
            version: VERSION,
            scan_root: None,
            scan_all_drives: false,
            excluded: vec![],
            sections: vec![],
        },
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    for scope in Scope::ALL {
        let source = routing.join(format!("{}.toml", scope.name()));
        let raw = match fs::read_to_string(&source) {
            Err(e) if scope == Scope::Archive && e.kind() == io::ErrorKind::NotFound => continue,
            result => result.map_err(|e| format!("{}: {e}", source.display()))?,
        };
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Routes {
            version: u32,
            #[serde(default)]
            sections: Vec<Section>,
        }
        let routes: Routes =
            toml::from_str(&raw).map_err(|e| format!("{}: {e}", source.display()))?;
        if routes.version != 5 {
            return Err(format!("{} requires version = 5", source.display()));
        }
        config
            .sections
            .extend(routes.sections.into_iter().map(|mut section| {
                section.scope = scope;
                section
            }));
    }
    config.validate()?;
    toml::to_string(&config).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_requires_starred_keys_for_roots_and_items() {
        let root = std::env::temp_dir();
        let text = format!(
            "version=6\n[[sections]]\nroot={}\njump_root=true\nis_starred=true\nitems=[{{path='repo', is_starred=true}}]\n",
            serde_json::json!(root),
        );
        let config = Config::parse(&text).unwrap();
        let canonical = toml::to_string(&config).unwrap();
        assert_eq!(canonical.matches("is_starred = true").count(), 2);
        Config::parse(&canonical).unwrap();
        let legacy_root = text.replace("\nis_starred=", "\nis_favourite=");
        let legacy_item = text.replace(", is_starred=", ", is_favourite=");
        assert!(Config::parse(&legacy_root).is_err());
        assert!(Config::parse(&legacy_item).is_err());
    }

    #[test]
    fn rejects_escape_and_ambiguous_scan_settings() {
        let root = std::env::temp_dir();
        for item in ["", ".", "../other", "x/../y", "/absolute"] {
            let text = format!(
                "version=6\n[[sections]]\nroot={}\nitems=[{}]",
                serde_json::json!(root),
                serde_json::json!(item)
            );
            assert!(Config::parse(&text).is_err(), "{item}");
        }
        let text = format!(
            "version=6\nscan_all_drives=true\nscan_root={}",
            serde_json::json!(root)
        );
        assert!(Config::parse(&text).is_err());
    }
}
