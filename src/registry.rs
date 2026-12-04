use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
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
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
#[repr(u8)]
pub enum Domain {
    #[default]
    #[value(alias = "1")]
    Personal = 1,
    #[value(alias = "2")]
    Work = 2,
    #[value(alias = "3")]
    PersonalArchive = 3,
    #[value(alias = "4")]
    WorkArchive = 4,
}

impl Domain {
    pub const ALL: [Self; 4] = [
        Self::Personal,
        Self::Work,
        Self::PersonalArchive,
        Self::WorkArchive,
    ];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Work => "work",
            Self::PersonalArchive => "personal-archive",
            Self::WorkArchive => "work-archive",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|domain| domain.name() == name)
    }

    pub(crate) fn from_number(input: &str) -> Option<Self> {
        match input {
            "1" => Some(Self::Personal),
            "2" => Some(Self::Work),
            "3" => Some(Self::PersonalArchive),
            "4" => Some(Self::WorkArchive),
            _ => None,
        }
    }

    fn for_entry(scope: Scope, archived: bool) -> Option<Self> {
        match (scope, archived) {
            (Scope::Personal, false) => Some(Self::Personal),
            (Scope::Work, false) => Some(Self::Work),
            (Scope::Personal, true) => Some(Self::PersonalArchive),
            (Scope::Work, true) => Some(Self::WorkArchive),
            (Scope::Archive, _) => None,
        }
    }
}

pub type DestinationNames = BTreeMap<PathBuf, String>;

#[derive(Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub scope: Scope,
    pub available: bool,
    pub jump_root: bool,
    #[serde(skip)]
    pub domain: Option<Domain>,
    #[serde(skip)]
    pub is_favourite: bool,
    #[serde(skip)]
    pub section_root: PathBuf,
}

pub struct Registry {
    pub entries: Vec<Entry>,
    /// Names used for jump history, including roots selected from the grouped view.
    pub names: DestinationNames,
}

pub struct Sector<'a> {
    pub root: &'a Path,
    pub root_entry: Option<&'a Entry>,
    pub items: Vec<&'a Entry>,
}

impl Registry {
    pub fn new(config: &Config) -> Self {
        let mut sections: Vec<_> = config.sections.iter().collect();
        sections.sort_by(|a, b| compare_paths(&a.root, &b.root));
        let paths: Vec<_> = sections
            .iter()
            .flat_map(|s| s.destinations().map(|destination| destination.path))
            .collect();
        let mut names = destination_names(&paths);
        let mut entries = Vec::with_capacity(paths.len());
        for section in sections {
            let mut destinations: Vec<_> = section.destinations().collect();
            destinations.sort_by(|a, b| compare_paths(&a.path, &b.path));
            entries.extend(destinations.into_iter().map(|destination| {
                let path = destination.path;
                Entry {
                    name: names[&path].clone(),
                    available: if destination.jump_root {
                        path.is_dir()
                    } else {
                        path.join(".git").exists()
                    },
                    path,
                    scope: if destination.is_archived {
                        Scope::Archive
                    } else {
                        section.scope
                    },
                    jump_root: destination.jump_root,
                    domain: Domain::for_entry(section.scope, destination.is_archived),
                    is_favourite: destination.is_favourite,
                    section_root: section.root.clone(),
                }
            }));
            // Use the full path for roots without a registered destination name.
            names
                .entry(section.root.clone())
                .or_insert_with(|| section.root.display().to_string());
        }
        Self { entries, names }
    }

    pub fn in_domain(&self, domain: Option<Domain>) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(move |entry| domain.is_none_or(|value| entry.domain == Some(value)))
    }

    pub fn lookup(&self, name: &str) -> Result<&Path, String> {
        self.find(name)?
            .map(|entry| entry.path.as_path())
            .ok_or_else(|| format!("Unknown destination: {name}"))
    }

    pub(crate) fn find(&self, name: &str) -> Result<Option<&Entry>, String> {
        let exact = self.entries.iter().find(|e| e.name == name);
        let entry = if let Some(entry) = exact {
            entry
        } else {
            let folded = name.to_lowercase();
            let mut matching = self
                .entries
                .iter()
                .filter(|e| e.name.to_lowercase() == folded);
            match (matching.next(), matching.next()) {
                (Some(entry), None) => entry,
                _ => {
                    let alternatives = self
                        .entries
                        .iter()
                        .filter(|e| {
                            e.name
                                .rsplit('/')
                                .next()
                                .is_some_and(|leaf| leaf.to_lowercase() == folded)
                        })
                        .map(|e| e.name.as_str())
                        .collect::<Vec<_>>();
                    if alternatives.is_empty() {
                        return Ok(None);
                    }
                    return Err(format!(
                        "Ambiguous destination {name}: {}",
                        alternatives.join(", ")
                    ));
                }
            }
        };
        if entry.available {
            Ok(Some(entry))
        } else {
            Err(format!(
                "{} is registered but unavailable: {}",
                entry.name,
                entry.path.display()
            ))
        }
    }

    pub fn sectors(&self, domain: Domain) -> Vec<Sector<'_>> {
        let mut sectors: Vec<Sector> = Vec::new();
        for entry in self.in_domain(Some(domain)).filter(|e| e.available) {
            if sectors.last().is_none_or(|s| s.root != entry.section_root) {
                sectors.push(Sector {
                    root: &entry.section_root,
                    root_entry: None,
                    items: Vec::new(),
                });
            }
            let sector = sectors.last_mut().expect("current section");
            if entry.jump_root {
                sector.root_entry = Some(entry);
            } else {
                sector.items.push(entry);
            }
        }
        sectors
    }

    pub(crate) fn favourite_rows(&self, domain: Option<Domain>) -> Vec<(String, &Entry)> {
        let mut rows = Vec::new();
        for domain in Domain::ALL
            .into_iter()
            .filter(|value| domain.is_none_or(|domain| domain == *value))
        {
            for (group, sector) in self.sectors(domain).into_iter().enumerate() {
                let prefix = format!("{}{}", domain.number(), label_for_index(group));
                if let Some(root) = sector.root_entry.filter(|entry| entry.is_favourite) {
                    rows.push((format!("{prefix}0"), root));
                }
                for (index, entry) in sector.items.into_iter().enumerate() {
                    if entry.is_favourite {
                        rows.push((format!("{prefix}{}", index + 1), entry));
                    }
                }
            }
        }
        rows
    }
}

pub fn selector_shaped(target: &str) -> bool {
    let prefix = target.trim_end_matches(|c: char| c.is_ascii_digit());
    let label = prefix.trim_end();
    !label.is_empty()
        && prefix.len() < target.len()
        && label.bytes().all(|c| c.is_ascii_alphabetic())
}

pub(crate) fn domain_selector(input: &str) -> Option<(Domain, &str)> {
    let (number, selector) = input.split_at_checked(1)?;
    let domain = Domain::from_number(number)?;
    (selector_shaped(selector) && !selector.contains(char::is_whitespace))
        .then_some((domain, selector))
}

pub fn select<'a>(
    sectors: &[Sector<'a>],
    input: &str,
    favourites: bool,
) -> Result<&'a Path, &'static str> {
    let input = input.trim();
    let split = input
        .find(|c: char| !c.is_ascii_alphabetic())
        .ok_or("Expected a selector such as A1")?;
    let sector = index_for_label(&input[..split])
        .and_then(|i| sectors.get(i))
        .ok_or("No such sector")?;
    let position = input[split..].trim_start();
    if !position.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Expected a selector such as A1");
    }
    let position = position
        .parse::<usize>()
        .map_err(|_| "Expected a selector such as A1")?;
    let (path, is_favourite) = match position.checked_sub(1) {
        Some(i) => {
            let entry = sector.items.get(i).ok_or("No such project")?;
            (entry.path.as_path(), entry.is_favourite)
        }
        None if sector.root.is_dir() => (
            sector.root,
            sector.root_entry.is_some_and(|entry| entry.is_favourite),
        ),
        None => return Err("Section root is unavailable"),
    };
    if favourites && !is_favourite {
        return Err("Destination is not a favourite");
    }
    Ok(path)
}

fn destination_names(paths: &[PathBuf]) -> DestinationNames {
    // Count suffixes across every scope, including unavailable destinations.
    let mut counts = BTreeMap::new();
    for path in paths {
        let parts = normal_components(path);
        for i in 0..parts.len() {
            *counts.entry(parts[i..].join("/")).or_insert(0usize) += 1;
        }
    }
    paths
        .iter()
        .map(|path| {
            let parts = normal_components(path);
            let name = (0..parts.len())
                .rev()
                .map(|i| parts[i..].join("/"))
                .find(|s| counts[s] == 1)
                .unwrap_or_else(|| {
                    path.to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/")
                });
            (path.clone(), name)
        })
        .collect()
}

fn normal_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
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

pub fn compare_paths(left: &Path, right: &Path) -> Ordering {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn label_and_natural_order_extend_past_single_characters() {
        for (i, label) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
            assert_eq!(label_for_index(i), label);
            assert_eq!(index_for_label(&label.to_lowercase()), Some(i));
        }
        let mut paths = ["repo10", "repo02", "repo2", "repo999999999999999999999999"];
        paths.sort_by(|a, b| compare_paths(Path::new(a), Path::new(b)));
        assert_eq!(
            paths,
            ["repo2", "repo02", "repo10", "repo999999999999999999999999"]
        );
    }
    #[test]
    fn names_stay_unique_when_one_full_path_is_another_paths_suffix() {
        let names = destination_names(&[
            PathBuf::from("/alpha/api"),
            PathBuf::from("/nested/alpha/api"),
            PathBuf::from("/group/beta/api"),
        ]);
        assert_eq!(
            names
                .values()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
        assert!(names.values().any(|name| name == "beta/api"));
    }
}
