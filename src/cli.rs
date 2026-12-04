use crate::registry::Domain;
use crate::ui;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "hop", version = concat!("v", env!("CARGO_PKG_VERSION")), about = "Jump to a registered project",
    styles = ui::HELP_STYLES,
    disable_help_flag = true,
    arg(clap::Arg::new("help").long("help").global(true).action(clap::ArgAction::Help).help("Print help")),
    after_help = "Use 1 to open Personal groups, 2A1 for Work's first item in group A, 2A0 for its root, or A1 in the default domain. Use -f 1 for the first ranked destination in the default domain and ~ for the Hop home.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Action>,
    /// Project name, domain number, group code, ranked position with -f, or ~
    pub target: Option<String>,
    /// Show favourites using their domain codes
    #[arg(short = 's', long, global = true)]
    pub favourites: bool,
    /// Rank available destinations by successful jumps
    #[arg(short = 'f', long, global = true)]
    pub frequent: bool,
    /// Copy the selected path to the system clipboard
    #[arg(short = 'c', long)]
    pub copy_path: bool,
    /// Show diagnostics on stderr
    #[arg(short = 'v', long, global = true)]
    pub verbose: bool,
    /// Store the default domain in the current Hop home
    #[arg(
        long,
        alias = "set-default-scope",
        group = "operation",
        conflicts_with = "target"
    )]
    pub set_default_domain: Option<Domain>,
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
        /// Domain name or number
        domain: Option<Domain>,
        /// Emit JSON registry entries, including unavailable destinations
        #[arg(long)]
        json: bool,
        /// Include the full registry in the JSON output
        #[arg(
            long,
            alias = "all-scopes",
            requires = "json",
            conflicts_with = "domain"
        )]
        all_domains: bool,
    },
    /// Print one registered path across all domains, including reserved names
    Path { name: String },
    /// Create an example config.toml if it does not exist
    Init,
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
    /// Show domain numbers and registered and available item counts
    #[command(alias = "scopes")]
    Domains,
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

    pub fn validate(&self) -> Result<(), String> {
        let operation = self.shell_init
            || self.record_jump_failed
            || self.record_jump.is_some()
            || self.set_default_domain.is_some();
        if self.command.is_some() && (operation || self.target.is_some() || self.copy_path) {
            return Err("A subcommand cannot be combined with a jump or another operation".into());
        }
        if operation && self.copy_path {
            return Err("--copy-path requires a jump".into());
        }
        if (self.favourites || self.frequent)
            && (operation || !matches!(self.command, None | Some(Action::List { .. })))
        {
            return Err("--favourites and --frequent apply to jumps and lists".into());
        }
        if self.frequent && matches!(self.command, Some(Action::List { json: true, .. })) {
            return Err("--frequent applies to human lists".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, error::ErrorKind};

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
    fn help_requires_the_long_option_including_on_subcommands() {
        for args in [&["hop", "--help"][..], &["hop", "list", "--help"]] {
            assert_eq!(
                Cli::try_parse_from(args).unwrap_err().kind(),
                ErrorKind::DisplayHelp
            );
        }
        for args in [&["hop", "-h"][..], &["hop", "list", "-h"], &["hop", "-fsh"]] {
            assert_eq!(
                Cli::try_parse_from(args).unwrap_err().kind(),
                ErrorKind::UnknownArgument
            );
        }
    }

    #[test]
    fn paths_take_literal_names_and_lists_accept_domain_names_or_numbers() {
        for name in ["A1", "list", "12"] {
            assert!(
                matches!(Cli::try_parse_from(["hop", "path", name]).unwrap().command, Some(Action::Path { name: n }) if n == name)
            );
        }
        for domain in ["work", "2"] {
            assert!(matches!(
                Cli::try_parse_from(["hop", "list", domain])
                    .unwrap()
                    .command,
                Some(Action::List {
                    domain: Some(Domain::Work),
                    ..
                })
            ));
        }
    }

    #[test]
    fn retired_scope_options_are_rejected() {
        let retired: &[&[&str]] = &[
            &["hop", "--scope", "work"],
            &["hop", "-p"],
            &["hop", "-w"],
            &["hop", "-a"],
        ];
        for &args in retired {
            assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
        }
    }
}
