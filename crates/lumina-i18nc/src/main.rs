//! `lumina-i18nc`: compile and validate `.lumi` locale files.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [command, dir, rest @ ..]
            if command == "build" || command == "check" || command == "stats" =>
        {
            match command.as_str() {
                "check" => lumina_i18nc::check_locales(Path::new(dir))
                    .map(|count| format!("ok: {count} translations checked")),
                "stats" => lumina_i18nc::locale_stats(Path::new(dir)),
                "build" => match rest {
                    [flag, output] if flag == "--output" => {
                        lumina_i18nc::build_locales_to(Path::new(dir), Path::new(output))
                            .map(|bytes| format!("wrote {output} ({bytes} bytes)"))
                    }
                    _ => Err("usage: lumina-i18nc build <locales-dir> --output <i18n.bin>".into()),
                },
                _ => unreachable!(),
            }
        }
        [command, output] if command == "extract" => {
            lumina_i18nc::extract_template(Path::new(output))
                .map(|bytes| format!("wrote {output} ({bytes} bytes)"))
        }
        [command, flag, output] if command == "extract" && flag == "--output" => {
            lumina_i18nc::extract_template(Path::new(output))
                .map(|bytes| format!("wrote {output} ({bytes} bytes)"))
        }
        [command, blob] if command == "dump" => lumina_i18nc::dump_blob(Path::new(blob)),
        _ => Err("usage: lumina-i18nc <build|check|extract|dump|stats> ...".into()),
    };
    match result {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
}
