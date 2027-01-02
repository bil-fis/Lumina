//! `lumina-i18nc`: compile and validate `.lumi` locale files.
//!
//! Locale files are discovered by scanning a directory (default `locales/`,
//! overridable with `--locales-dir <path>` or a legacy positional directory
//! argument). No locale list is hard-coded: any `*.lumi` added to the
//! directory is compiled into the blob automatically.

use std::path::{Path, PathBuf};

const DEFAULT_LOCALES_DIR: &str = "locales";

/// Resolves the locales directory for a subcommand.
///
/// Accepts `--locales-dir <path>` or a legacy positional directory argument;
/// falls back to [`DEFAULT_LOCALES_DIR`].
fn locales_dir(rest: &[String]) -> Result<PathBuf, String> {
    let mut iter = rest.iter();
    while let Some(value) = iter.next() {
        if value == "--locales-dir" {
            return iter
                .next()
                .map(PathBuf::from)
                .ok_or_else(|| "--locales-dir requires a value".to_owned());
        }
    }
    match rest.first() {
        Some(first) if !first.starts_with('-') => Ok(PathBuf::from(first)),
        _ => Ok(PathBuf::from(DEFAULT_LOCALES_DIR)),
    }
}

/// Runs one subcommand and returns the message to print.
fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("check") => {
            let report = lumina_i18nc::check_locales_detailed(&locales_dir(&args[1..])?)?;
            let mut message = format!("ok: {} translations checked", report.translations);
            for warning in &report.warnings {
                message.push_str(&format!("\nwarning: {warning}"));
            }
            Ok(message)
        }
        Some("stats") => lumina_i18nc::locale_stats(&locales_dir(&args[1..])?),
        Some("build") => {
            let dir = locales_dir(&args[1..])?;
            let rest: Vec<&String> = args[1..].iter().collect();
            let output = match rest.iter().position(|flag| flag.as_str() == "--output") {
                Some(index) => rest
                    .get(index + 1)
                    .map(|value| PathBuf::from(value.as_str()))
                    .ok_or_else(|| "--output requires a value".to_owned())?,
                None => return Err("usage: lumina-i18nc build --output <i18n.bin>".into()),
            };
            let locales = lumina_i18nc::load_locales(&dir)?;
            let keys = locales.first().map_or(0, |locale| locale.messages.len());
            lumina_i18nc::build_locales_to(&dir, &output).map(|bytes| {
                format!(
                    "wrote {} ({} bytes, {} locales, {} keys per locale)",
                    output.display(),
                    bytes,
                    locales.len(),
                    keys
                )
            })
        }
        Some("extract") => match args.get(1).map(String::as_str) {
            Some("--output") => match args.get(2) {
                Some(output) => lumina_i18nc::extract_template(Path::new(output))
                    .map(|bytes| format!("wrote {output} ({bytes} bytes)")),
                None => Err("--output requires a value".into()),
            },
            Some(output) => lumina_i18nc::extract_template(Path::new(output))
                .map(|bytes| format!("wrote {output} ({bytes} bytes)")),
            None => Err("usage: lumina-i18nc extract --output <template.lumi>".into()),
        },
        Some("dump") => match args.get(1) {
            Some(blob) => lumina_i18nc::dump_blob(Path::new(blob)),
            None => Err("usage: lumina-i18nc dump <i18n.bin>".into()),
        },
        _ => Err(
            "usage: lumina-i18nc <build|check|extract|dump|stats> [--locales-dir <dir>] ...".into(),
        ),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
}
