use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::registry::{Entry, Scope, Sector, label_for_index};
use crate::usage;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use serde_json::json;

pub fn color_enabled() -> bool {
    io::stderr().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").as_deref() != Ok("dumb")
}

fn paint(color: bool, code: &str, value: &str) -> String {
    if color {
        format!("\x1b[{code}m{value}\x1b[0m")
    } else {
        value.to_owned()
    }
}

pub fn render(sectors: &[Sector], scope: Scope, color: bool) {
    eprintln!("Projects ({})", scope.name());
    for (i, section) in sectors.iter().enumerate() {
        let label = label_for_index(i);
        eprintln!(
            "  {}.  {}",
            paint(color, "33", &label),
            paint(color, "1", &section.root.display().to_string())
        );
        for (j, entry) in section.items.iter().enumerate() {
            let item = entry
                .path
                .strip_prefix(section.root)
                .expect("section descendant");
            eprintln!(
                "     {} {}",
                paint(color, "36", &format!("{label}{})", j + 1)),
                item.display()
            );
        }
    }
}

pub fn render_frequent(rows: &[(&Entry, u64)], scope: Scope, color: bool) {
    eprintln!("Frequent projects ({})", scope.name());
    for (i, (entry, jumps)) in rows.iter().enumerate() {
        eprintln!(
            "  {} {}  {}  {jumps} {}",
            paint(color, "36", &format!("{})", i + 1)),
            entry.name,
            entry.path.display(),
            if *jumps == 1 { "jump" } else { "jumps" }
        );
    }
}

pub fn prompt<'a>(
    frequent: bool,
    copy: bool,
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
        eprint!("  > {} {selector}: ", if copy { "copy" } else { "jump to" });
        io::stderr().flush().map_err(|e| e.to_string())?;
        let input = read_choice().map_err(|e| format!("Cannot read selector: {e}"))?;
        let selected = if input.is_empty() {
            None
        } else {
            match resolve(&input) {
                Ok(path) => Some(path),
                Err(message) => {
                    eprintln!("  {message}");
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
