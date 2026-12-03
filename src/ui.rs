use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::registry::{Entry, Scope, Sector, label_for_index};
use crate::usage;
use clap::builder::styling::{AnsiColor, Style, Styles};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use serde_json::json;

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

fn heading(
    out: &mut impl Write,
    scope: Scope,
    color: bool,
    title: &str,
    rule: &str,
) -> io::Result<()> {
    writeln!(
        out,
        "\n  {} {} {}\n",
        paint(color, YELLOW, "*"),
        paint(color, BOLD, "Hop"),
        paint(color, DIM, format_args!("({VERSION})"))
    )?;
    let rule = paint(color, DIM, rule);
    writeln!(
        out,
        "  {rule} {} {rule}",
        paint(color, BLUE, format_args!("{title} ({})", scope.name()))
    )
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
    scope: Scope,
    home: Option<&Path>,
    color: bool,
) -> io::Result<()> {
    heading(out, scope, color, "Projects", "--------------")?;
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

pub fn render_frequent(
    out: &mut impl Write,
    rows: &[(&Entry, u64)],
    scope: Scope,
    home: Option<&Path>,
    color: bool,
) -> io::Result<()> {
    heading(out, scope, color, "Frequent projects", "-----------")?;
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

pub fn prompt<'a>(
    frequent: bool,
    copy: bool,
    color: bool,
    resolve: impl Fn(&str) -> Result<&'a Path, &'static str>,
) -> Result<Option<&'a Path>, String> {
    let start = (io::stdin().is_terminal() && !copy).then(Instant::now);
    let mode = if frequent { "frequent" } else { "default" };
    let selector = if frequent {
        "<position>"
    } else {
        "<sector><position>"
    };
    loop {
        eprint!(
            "  {} {} {}: ",
            paint(color, BLUE, ">"),
            paint(color, BOLD, if copy { "copy" } else { "jump to" }),
            paint(color, DIM, selector)
        );
        io::stderr().flush().map_err(|e| e.to_string())?;
        let input = read_choice().map_err(|e| format!("Cannot read selector: {e}"))?;
        let selected = if input.is_empty() {
            None
        } else {
            match resolve(&input) {
                Ok(path) => Some(path),
                Err(message) => {
                    eprintln!(
                        "  {} {}",
                        paint(color, RED, "x"),
                        paint(color, RED, message)
                    );
                    continue;
                }
            }
        };
        let result = if selected.is_some() {
            "selected"
        } else {
            "canceled"
        };
        if let Some(start) = start {
            usage::record_search(mode, result, start.elapsed());
        }
        if selected.is_none() {
            usage::event("project_selection", "canceled", json!({"mode":mode}));
        }
        return Ok(selected);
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
            section_root: root.clone(),
        };
        let sections = [Sector {
            root: &root,
            jump_root: false,
            items: vec![&entry],
        }];
        let mut buf = Vec::new();
        render(&mut buf, &sections, Scope::Personal, Some(&home), true).unwrap();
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
            Scope::Personal,
            Some(&home),
            true,
        )
        .unwrap();
        let frequent = String::from_utf8(buf).unwrap();
        assert!(frequent.contains("\x1b[94mFrequent projects (personal)"));
        assert!(frequent.contains("\x1b[2m12 jumps"));
        let mut buf = Vec::new();
        render(&mut buf, &sections, Scope::Personal, Some(&home), false).unwrap();
        let plain = String::from_utf8(buf).unwrap();
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains(&format!("A.  dev-tools (~{sep}projects{sep})")));
        assert!(plain.lines().any(|line| line.trim_start() == "1) sample"));
    }
}
