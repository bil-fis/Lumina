mod args;
mod check;
mod run;

use args::{help_text, parse_args, Command};
use check::run_check;
use run::run_file;

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let no_args = raw.is_empty();

    let cli = match parse_args(raw.into_iter()) {
        Ok(value) => value,
        Err(message) => {
            eprintln!("error: {}", message);
            std::process::exit(2);
        }
    };

    let exit_code = match cli.command {
        Command::Help => {
            print!("{}", help_text());
            if no_args {
                2
            } else {
                0
            }
        }
        Command::Version => {
            println!("lumina {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Command::Check => run_check(&cli.files, cli.dump_ast, cli.dump_doc, cli.deny_warnings),
        Command::Run => run_file(&cli.files[0], cli.tier),
    };

    std::process::exit(exit_code);
}
