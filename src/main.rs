use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match hop::Cli::try_parse() {
        Ok(args) => args,
        Err(error) => {
            eprint!("{error}");
            return ExitCode::from(error.exit_code() as u8);
        }
    };
    match hop::run(args) {
        Ok(status) => ExitCode::from(status),
        Err(message) => {
            eprintln!("hop: {message}");
            ExitCode::FAILURE
        }
    }
}
