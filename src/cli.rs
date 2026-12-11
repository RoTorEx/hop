use crate::ui;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "hop", version = concat!("v", env!("CARGO_PKG_VERSION")), about = "Jump to a registered project",
    styles = ui::HELP_STYLES,
    disable_help_flag = true,
    arg(clap::Arg::new("help").long("help").global(true).action(clap::ArgAction::Help).help("Print help")),
    after_help = "Name a domain by its alias or full name: p (personal), w (work), pa (personal-archive) or wa (work-archive). Use `hop w` to open Work, `hop w a1` or `hop w/a1` for Work's first item in group A, and `hop w a0` for its root. Aliases are set in the [domains] table of config.toml. Use -f 1 for the first ranked destination across domains, -f w 1 within Work, and ~ for the Hop home.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Action>,
    /// Project name, domain, domain/code, ranked position with -f, or ~
    #[arg(value_name = "TARGET")]
    pub target: Option<String>,
    /// Group code such as a1 after a domain, or a ranked position with -f
    #[arg(value_name = "CODE", requires = "target")]
    pub code: Option<String>,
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
    pub refresh_update_check: bool,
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
        /// Domain alias or full name; omit for all domains
        domain: Option<String>,
        /// Emit JSON registry entries, including unavailable destinations
        #[arg(long)]
        json: bool,
    },
    /// Print one registered path across all domains, including reserved names
    Path { name: String },
    /// Create an example config.toml if it does not exist
    Init,
    /// Validate config.toml and show its path
    Config,
    /// Report discovered Git repositories and unavailable destinations
    Scan {
        #[arg(long)]
        root: Option<PathBuf>,
    },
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
            || self.refresh_update_check;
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
        assert!(plain.contains("scan") && plain.contains("path"));
        let commands: Vec<_> = plain
            .lines()
            .filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next())
            .collect();
        for removed in ["migrate", "domains", "scopes"] {
            assert!(!commands.contains(&removed), "{removed}: {plain}");
        }
        assert!(!plain.contains("all-domains") && !plain.contains("all-scopes"));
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
    fn paths_take_literal_names_and_lists_pass_the_domain_token_through() {
        for name in ["A1", "list", "12", "w/a1"] {
            assert!(
                matches!(Cli::try_parse_from(["hop", "path", name]).unwrap().command, Some(Action::Path { name: n }) if n == name)
            );
        }
        // Aliases come from config.toml, so the CLI keeps the raw token.
        for domain in ["work", "w", "job"] {
            assert!(matches!(
                Cli::try_parse_from(["hop", "list", domain])
                    .unwrap()
                    .command,
                Some(Action::List {
                    domain: Some(d),
                    ..
                }) if d == domain
            ));
        }
    }

    #[test]
    fn a_jump_takes_a_domain_and_a_code_as_two_words() {
        let cli = Cli::try_parse_from(["hop", "w", "a2"]).unwrap();
        assert_eq!(cli.target.as_deref(), Some("w"));
        assert_eq!(cli.code.as_deref(), Some("a2"));
        let cli = Cli::try_parse_from(["hop", "-fs", "w", "1"]).unwrap();
        assert!(cli.frequent && cli.favourites);
        assert_eq!(
            (cli.target.as_deref(), cli.code.as_deref()),
            (Some("w"), Some("1"))
        );
        let cli = Cli::try_parse_from(["hop", "w/a2"]).unwrap();
        assert_eq!((cli.target.as_deref(), cli.code), (Some("w/a2"), None));
        assert_eq!(
            Cli::try_parse_from(["hop", "w", "a", "2"])
                .unwrap_err()
                .kind(),
            ErrorKind::UnknownArgument
        );
        let subcommand = Cli::try_parse_from(["hop", "list", "w", "a2"]);
        assert!(subcommand.is_err());
    }

    #[test]
    fn removed_commands_and_options_are_rejected() {
        let removed: &[&[&str]] = &[
            &["hop", "--scope", "work"],
            &["hop", "-p"],
            &["hop", "-w"],
            &["hop", "-a"],
            &["hop", "--set-default-domain", "work"],
            &["hop", "--set-default-scope", "work"],
            &["hop", "list", "--json", "--all-domains"],
            &["hop", "list", "--json", "--all-scopes"],
        ];
        for &args in removed {
            assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
        }
    }
}
