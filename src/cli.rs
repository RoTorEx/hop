use crate::registry::Scope;
use crate::ui;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "hop", version = concat!("v", env!("CARGO_PKG_VERSION")), about = "Jump to a registered project",
    styles = ui::HELP_STYLES,
    disable_version_flag = true,
    arg(clap::Arg::new("version").long("version").short('V').short_alias('v').action(clap::ArgAction::Version).help("Print version")),
    after_help = "Use A1 for a section item, A0 for its root, a number for a frequent position, or ~ for the Hop home.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Action>,
    /// Project name, section selector, frequent position or ~
    pub target: Option<String>,
    /// Override the saved scope for this jump or list
    #[arg(long, global = true)]
    scope: Option<Scope>,
    /// Use the personal scope for this jump or list
    #[arg(short = 'p', global = true)]
    personal: bool,
    /// Use the work scope for this jump or list
    #[arg(short = 'w', global = true)]
    work: bool,
    /// Use the archive scope for this jump or list
    #[arg(short = 'a', global = true)]
    archive: bool,
    /// Rank available destinations by successful jumps
    #[arg(long, global = true)]
    pub frequent: bool,
    /// Copy the selected path to the system clipboard
    #[arg(short = 'c', long)]
    pub copy_path: bool,
    /// Store the default scope in the current Hop home
    #[arg(long, group = "operation", conflicts_with = "target")]
    pub set_default_scope: Option<Scope>,
    /// Generate integration for the calling shell
    #[arg(long, group = "operation", conflicts_with = "target")]
    pub shell_init: bool,
    #[arg(long, hide = true, requires = "shell_init")]
    pub install_loader: bool,
    #[arg(long, hide = true, global = true)]
    pub shell_bridge: bool,
    #[arg(long, hide = true, group = "operation", conflicts_with = "target")]
    pub record_jump: Option<PathBuf>,
    #[arg(long, hide = true, requires = "record_jump")]
    pub record_from: Option<PathBuf>,
    #[arg(long, hide = true, group = "operation", conflicts_with = "target")]
    pub record_jump_failed: bool,
    /// Disable terminal colors
    #[arg(long, global = true)]
    pub no_color: bool,
}

#[derive(Debug, Subcommand)]
pub enum Action {
    /// Preview the available destinations
    List {
        /// Emit JSON registry entries, including unavailable destinations
        #[arg(long)]
        json: bool,
        /// Include personal, work and archive in the JSON output
        #[arg(long, requires = "json", conflicts_with = "scope")]
        all_scopes: bool,
    },
    /// Print one registered path across all scopes, including reserved names
    Path { name: String },
    /// Validate config.toml and show its path
    Config,
    /// Print a version 6 preview of version 5 routing
    Migrate {
        /// Save the preview to a new file
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Report discovered Git repositories and unavailable destinations
    Scan {
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Show registered and available item counts by scope
    Scopes,
    /// Show lifetime jumps and retained interactive search times
    Stats,
    /// Update the installed Unix binary and shell bridge
    Update,
}

impl Cli {
    pub fn print_parse_message(error: &clap::Error) {
        // Help and version can stop parsing before clap returns the global flags.
        let color = ui::color_enabled()
            && !std::env::args_os()
                .skip(1)
                .take_while(|arg| arg != "--")
                .any(|arg| arg == "--no-color");
        match error.kind() {
            clap::error::ErrorKind::DisplayHelp => eprintln!("{}\n", ui::version_title(color)),
            clap::error::ErrorKind::DisplayVersion => {
                eprintln!("{}", ui::version_title(color));
                return;
            }
            _ => {}
        }
        if color {
            eprint!("{}", error.render().ansi());
        } else {
            eprint!("{error}");
        }
    }

    pub fn validate(&self) -> Result<Option<Scope>, String> {
        let operation = self.shell_init
            || self.record_jump_failed
            || self.record_jump.is_some()
            || self.set_default_scope.is_some();
        if self.command.is_some() && (operation || self.target.is_some() || self.copy_path) {
            return Err("A subcommand cannot be combined with a jump or another operation".into());
        }
        if operation && self.copy_path {
            return Err("--copy-path requires a jump".into());
        }
        // Global arguments can appear on either side of a subcommand.
        let mut scopes = [
            self.scope,
            self.personal.then_some(Scope::Personal),
            self.work.then_some(Scope::Work),
            self.archive.then_some(Scope::Archive),
        ]
        .into_iter()
        .flatten();
        let scope = scopes.next();
        if scopes.next().is_some() {
            return Err("Choose one scope with --scope, -p, -w, or -a".into());
        }
        if scope.is_some()
            && matches!(
                self.command,
                Some(Action::List {
                    all_scopes: true,
                    ..
                })
            )
        {
            return Err("Choose either --all-scopes or a single scope".into());
        }
        if (scope.is_some() || self.frequent)
            && (operation || !matches!(self.command, None | Some(Action::List { .. })))
        {
            return Err("Scope selection and --frequent apply to jumps and lists".into());
        }
        if self.frequent && matches!(self.command, Some(Action::List { json: true, .. })) {
            return Err("--frequent applies to human lists".into());
        }
        Ok(scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn help_styles_headings_and_keeps_registry_commands_in_plain_output() {
        let help = Cli::command().render_long_help();
        let styled = help.ansi().to_string();
        for heading in ["Usage", "Commands", "Options"] {
            assert!(styled.contains(&format!("\x1b[94m{heading}")), "{styled:?}");
        }
        let plain = help.to_string();
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("migrate") && plain.contains("path"));
    }

    #[test]
    fn paths_take_literal_names_and_scope_has_both_spellings() {
        for name in ["A1", "list", "12"] {
            assert!(
                matches!(Cli::try_parse_from(["hop", "path", name]).unwrap().command, Some(Action::Path { name: n }) if n == name)
            );
        }
        for args in [
            vec!["hop", "--scope=work", "list"],
            vec!["hop", "list", "--scope", "work"],
        ] {
            assert_eq!(
                Cli::try_parse_from(args).unwrap().validate().unwrap(),
                Some(Scope::Work)
            );
        }
    }

    #[test]
    fn scope_flags_conflict_with_other_scope_choices() {
        let conflicts: &[&[&str]] = &[
            &["hop", "-w", "-p"],
            &["hop", "-p", "--scope", "work"],
            &["hop", "-w", "list", "-a"],
            &["hop", "-w", "list", "--json", "--all-scopes"],
            &["hop", "list", "--json", "--all-scopes", "-w"],
        ];
        for &args in conflicts {
            assert!(
                Cli::try_parse_from(args).unwrap().validate().is_err(),
                "{args:?}"
            );
        }
    }
}
