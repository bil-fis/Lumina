mod args;
mod build;
mod check;
mod mproj;
mod run;

include!(concat!(env!("OUT_DIR"), "/i18n_section.rs"));

use args::{help_text, parse_args, Command};
use build::build_dispatch;
use check::run_check;
use run::run_file;

fn main() {
    lumina_diag::color::enable_vt_mode();
    lumina_diag::i18n::init();
    lumina_diag::i18n::register_section_bytes(Some(i18n_blob()));
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let no_args = raw.is_empty();

    let cli = match parse_args(raw.into_iter()) {
        Ok(value) => value,
        Err(message) => {
            eprintln!("error: {}", message);
            std::process::exit(2);
        }
    };
    lumina_diag::i18n::set_lang(cli.lang.clone());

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
        Command::Run => run_file(&cli.files[0], cli.tier, &cli.program_args),
        Command::Build => build_dispatch(&cli.files, cli.output.as_deref(), cli.single_file),
        Command::Explain { code } => {
            let lang = lumina_diag::i18n::current_lang();
            match lumina_diag::explain::lookup_with_lang(&code, lang) {
                Some(description) => {
                    println!("{code}");
                    println!();
                    print!("{description}");
                    0
                }
                None => {
                    eprintln!("unknown error code: {code}");
                    eprintln!("hint: error codes have the form LUMxxxx (e.g. LUM0304)");
                    2
                }
            }
        }
    };

    std::process::exit(exit_code);
}
