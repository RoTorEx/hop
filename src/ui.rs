use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::registry::{Domain, Entry, Registry, Sector, label_for_index};
use clap::builder::styling::{AnsiColor, Style, Styles};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

const BOLD: Style = Style::new().bold();
const DIM: Style = Style::new().dimmed();
const BLUE: Style = AnsiColor::BrightBlue.on_default();
const GRAY: Style = AnsiColor::BrightBlack.on_default();
const YELLOW: Style = AnsiColor::Yellow.on_default();
const CYAN: Style = AnsiColor::Cyan.on_default();
const GREEN: Style = AnsiColor::Green.on_default();
const RED: Style = AnsiColor::Red.on_default();
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub const HELP_STYLES: Styles = Styles::plain().header(BLUE).usage(BLUE);

pub fn color_enabled() -> bool {
    io::stderr().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").as_deref() != Ok("dumb")
}

fn paint(color: bool, style: Style, value: impl Display) -> String {
    let style = if color { style } else { Style::new() };
    format!("{style}{value}{style:#}")
}

pub fn version_title(color: bool) -> String {
    format!(
        "{} {}",
        paint(color, BOLD, "Hop"),
        paint(color, DIM, VERSION)
    )
}

fn heading(out: &mut impl Write, color: bool, title: impl Display, rule: &str) -> io::Result<()> {
    writeln!(
        out,
        "\n  {} {} {}\n",
        paint(color, YELLOW, "*"),
        paint(color, BOLD, "Hop"),
        paint(color, DIM, format_args!("({VERSION})"))
    )?;
    let rule = paint(color, DIM, rule);
    writeln!(out, "  {rule} {} {rule}", paint(color, BLUE, title))
}

fn parent_location(path: &Path, home: Option<&Path>) -> String {
    let parent = path.parent().unwrap_or(path);
    let mut display = match home.and_then(|root| parent.strip_prefix(root).ok()) {
        Some(relative) => Path::new("~").join(relative).display().to_string(),
        None => parent.display().to_string(),
    };
    if !display.ends_with(std::path::is_separator) {
        display.push(std::path::MAIN_SEPARATOR);
    }
    format!("({display})")
}

pub fn render(
    out: &mut impl Write,
    sectors: &[Sector],
    domain: Domain,
    home: Option<&Path>,
    color: bool,
) -> io::Result<()> {
    heading(
        out,
        color,
        format_args!("Projects ({})", domain.name()),
        "--------------",
    )?;
    for (i, section) in sectors.iter().enumerate() {
        let label = label_for_index(i);
        let name = section
            .root
            .file_name()
            .unwrap_or(section.root.as_os_str())
            .to_string_lossy();
        writeln!(
            out,
            "\n  {}.  {} {}",
            paint(color, YELLOW, &label),
            paint(color, BOLD, name),
            paint(color, GRAY, parent_location(section.root, home))
        )?;
        let width = section.items.len().to_string().len().max(2);
        for (j, entry) in section.items.iter().enumerate() {
            let item = entry
                .path
                .strip_prefix(section.root)
                .expect("section descendant");
            writeln!(
                out,
                "     {} {}",
                paint(color, CYAN, format_args!("{:>width$})", j + 1)),
                paint(color, GREEN, item.display())
            )?;
        }
    }
    writeln!(out)
}

pub(crate) fn render_domains(
    out: &mut impl Write,
    registry: &Registry,
    color: bool,
) -> io::Result<()> {
    heading(out, color, "Domains", "--------------")?;
    let width = Domain::ALL
        .iter()
        .map(|&domain| registry.alias(domain).len())
        .max()
        .unwrap_or(0)
        .max("KEY".len());
    writeln!(
        out,
        "\n  {:<width$} {:<16} {:>8} {:>9}",
        "KEY", "DOMAIN", "PROJECTS", "AVAILABLE"
    )?;
    for domain in Domain::ALL {
        let items = registry
            .in_domain(Some(domain))
            .filter(|entry| !entry.jump_root);
        let mut count = 0;
        let mut available = 0;
        for entry in items {
            count += 1;
            available += usize::from(entry.available);
        }
        writeln!(
            out,
            "  {} {:<16} {count:>8} {available:>9}",
            paint(
                color,
                CYAN,
                format_args!("{:<width$}", registry.alias(domain))
            ),
            domain.name()
        )?;
    }
    let legacy = registry
        .entries
        .iter()
        .filter(|entry| entry.domain.is_none())
        .count();
    if legacy > 0 {
        writeln!(
            out,
            "\nUnclassified archive: {legacy} destinations. Choose personal or work in config.toml and mark archived entries with is_archived = true."
        )?;
    }
    writeln!(out)
}

pub(crate) fn render_favourites(
    out: &mut impl Write,
    rows: &[(String, &Entry)],
    domain: Option<Domain>,
    home: Option<&Path>,
    color: bool,
) -> io::Result<()> {
    let title = domain.map_or_else(
        || "Favourite projects".to_owned(),
        |domain| format!("Favourite projects ({})", domain.name()),
    );
    heading(out, color, title, "-----------")?;
    writeln!(out)?;
    let width = rows.iter().map(|(code, _)| code.len()).max().unwrap_or(0);
    for (code, entry) in rows {
        writeln!(
            out,
            "  {} {} {}",
            paint(color, CYAN, format_args!("{code:>width$}")),
            paint(color, GREEN, &entry.name),
            paint(color, GRAY, parent_location(&entry.path, home))
        )?;
    }
    writeln!(out)
}

pub fn render_frequent(
    out: &mut impl Write,
    rows: &[(&Entry, u64)],
    title: &str,
    home: Option<&Path>,
    color: bool,
) -> io::Result<()> {
    heading(out, color, title, "-----------")?;
    writeln!(out)?;
    let position_width = rows.len().to_string().len();
    let jump_width = rows
        .iter()
        .map(|(_, jumps)| *jumps)
        .max()
        .unwrap_or(0)
        .to_string()
        .len();
    for (i, (entry, jumps)) in rows.iter().enumerate() {
        let unit = if *jumps == 1 { "jump" } else { "jumps" };
        writeln!(
            out,
            "  {} {} {} {}",
            paint(color, CYAN, format_args!("{:>position_width$})", i + 1)),
            paint(color, GREEN, &entry.name),
            paint(color, GRAY, parent_location(&entry.path, home)),
            paint(color, DIM, format_args!("{jumps:>jump_width$} {unit}"))
        )?;
    }
    writeln!(out)
}

pub(crate) fn prompt<T>(
    action: &str,
    selector: &str,
    color: bool,
    resolve: impl Fn(&str) -> Result<T, &'static str>,
) -> Result<Option<T>, String> {
    loop {
        eprint!(
            "  {} {} {}: ",
            paint(color, BLUE, ">"),
            paint(color, BOLD, action),
            paint(color, DIM, selector)
        );
        io::stderr().flush().map_err(|e| e.to_string())?;
        let input = read_choice().map_err(|e| format!("Cannot read selector: {e}"))?;
        if input.is_empty() {
            return Ok(None);
        }
        match resolve(&input) {
            Ok(value) => return Ok(Some(value)),
            Err(message) => eprintln!(
                "  {} {}",
                paint(color, RED, "x"),
                paint(color, RED, message)
            ),
        }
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

pub fn copy_path(path: &Path) -> Result<(), String> {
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
        let Ok(mut child) = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut input| input.write_all(value.as_bytes()).is_ok());
        if child.wait().is_ok_and(|s| s.success()) && written {
            eprintln!("Copied {}", path.display());
            return Ok(());
        }
    }
    Err(
        "Could not copy path. Install pbcopy, wl-copy, xclip, xsel, or PowerShell Set-Clipboard."
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Scope;

    #[test]
    fn grouped_and_frequent_views_style_names_locations_and_counts() {
        let home = std::env::temp_dir().join("hop-ui-home");
        let root = home.join("projects").join("dev-tools");
        let entry = Entry {
            name: "sample".into(),
            path: root.join("sample"),
            scope: Scope::Personal,
            available: true,
            jump_root: false,
            domain: Some(Domain::Personal),
            is_favourite: false,
            section_root: root.clone(),
        };
        let sections = [Sector {
            root: &root,
            root_entry: None,
            items: vec![&entry],
        }];
        let mut buf = Vec::new();
        render(&mut buf, &sections, Domain::Personal, Some(&home), true).unwrap();
        let menu = String::from_utf8(buf).unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        for expected in [
            "\x1b[33m*",
            "\x1b[1mHop",
            "\x1b[2m(v",
            "\x1b[94mProjects (personal)",
            "\x1b[1mdev-tools",
            &format!("\x1b[90m(~{sep}projects{sep})"),
            "\x1b[33mA\x1b[0m.",
            "\x1b[36m 1)\x1b[0m",
            "\x1b[32msample",
        ] {
            assert!(menu.contains(expected), "{expected:?} missing in {menu:?}");
        }
        let mut buf = Vec::new();
        render_frequent(
            &mut buf,
            &[(&entry, 12)],
            "Frequent projects (personal)",
            Some(&home),
            true,
        )
        .unwrap();
        let frequent = String::from_utf8(buf).unwrap();
        assert!(frequent.contains("\x1b[94mFrequent projects (personal)"));
        assert!(frequent.contains("\x1b[2m12 jumps"));
        let mut buf = Vec::new();
        render(&mut buf, &sections, Domain::Personal, Some(&home), false).unwrap();
        let plain = String::from_utf8(buf).unwrap();
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains(&format!("A.  dev-tools (~{sep}projects{sep})")));
        assert!(plain.lines().any(|line| line.trim_start() == "1) sample"));
    }
}
