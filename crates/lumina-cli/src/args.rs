use std::path::PathBuf;

/// Parsed command-line invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    /// Selected subcommand.
    pub command: Command,
    /// Source files passed to `check`.
    pub files: Vec<PathBuf>,
    /// Whether to print the parsed AST.
    pub dump_ast: bool,
    /// Whether to print extracted documentation.
    pub dump_doc: bool,
    /// Whether warnings should fail the command.
    pub deny_warnings: bool,
    /// Execution tier selected for `run`.
    pub tier: Tier,
    /// Arguments passed to the program after the script path (`run` only).
    /// The first element is the script path itself.
    pub program_args: Vec<String>,
    /// Output directory for `build`.
    pub output: Option<PathBuf>,
    /// Whether to build one self-contained executable.
    pub single_file: bool,
    /// Explicit language override (`--lang=zh-CN`).
    pub lang: Option<String>,
}

/// Execution tier for the `run` subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Interpreter tier.
    Interp,
    /// JIT tier (not implemented in this version).
    Jit,
    /// Automatic selection; currently resolves to the interpreter.
    Auto,
}

/// Top-level subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Syntax-check source files.
    Check,
    /// Compile and run a source file.
    Run,
    /// Build a native executable from a source file.
    Build,
    /// Show the explanation for a diagnostic code.
    Explain {
        /// Diagnostic code, e.g. `LUM0304`.
        code: String,
    },
    /// Print help text.
    Help,
    /// Print the compiler version.
    Version,
}

/// Parses command-line arguments.
pub fn parse_args(args: impl Iterator<Item = String>) -> Result<Cli, String> {
    let mut raw: Vec<String> = Vec::new();
    let mut lang: Option<String> = None;
    let mut iter = args;
    while let Some(argument) = iter.next() {
        if let Some(value) = argument.strip_prefix("--lang=") {
            lang = Some(value.to_owned());
        } else if argument == "--lang" {
            lang = Some(iter.next().ok_or("--lang requires a value")?);
        } else {
            raw.push(argument);
        }
    }
    let mut args = raw.into_iter().peekable();
    let Some(first) = args.next() else {
        return Ok(Cli {
            command: Command::Help,
            files: Vec::new(),
            dump_ast: false,
            dump_doc: false,
            deny_warnings: false,
            tier: Tier::Auto,
            program_args: Vec::new(),
            output: None,
            single_file: false,
            lang: lang.clone(),
        });
    };

    match first.as_str() {
        "--explain" | "-e" | "explain" => {
            let code = args
                .next()
                .ok_or("--explain requires a code (e.g. LUM0304)")?;
            Ok(Cli {
                command: Command::Explain { code },
                files: Vec::new(),
                dump_ast: false,
                dump_doc: false,
                deny_warnings: false,
                tier: Tier::Auto,
                program_args: Vec::new(),
                output: None,
                single_file: false,
                lang: lang.clone(),
            })
        }
        "help" | "--help" | "-h" => Ok(Cli {
            command: Command::Help,
            files: Vec::new(),
            dump_ast: false,
            dump_doc: false,
            deny_warnings: false,
            tier: Tier::Auto,
            program_args: Vec::new(),
            output: None,
            single_file: false,
            lang: lang.clone(),
        }),
        "--version" | "-V" => Ok(Cli {
            command: Command::Version,
            files: Vec::new(),
            dump_ast: false,
            dump_doc: false,
            deny_warnings: false,
            tier: Tier::Auto,
            program_args: Vec::new(),
            output: None,
            single_file: false,
            lang: lang.clone(),
        }),
        "check" => {
            let mut files = Vec::new();
            let mut dump_ast = false;
            let mut dump_doc = false;
            let mut deny_warnings = false;
            for argument in args {
                match argument.as_str() {
                    "--dump-ast" => dump_ast = true,
                    "--dump-doc" => dump_doc = true,
                    "--deny-warnings" => deny_warnings = true,
                    _ if argument.starts_with('-') => {
                        return Err(format!("unknown flag '{argument}'"));
                    }
                    _ => files.push(PathBuf::from(argument)),
                }
            }
            if files.is_empty() {
                return Err("check requires at least one file".to_owned());
            }
            Ok(Cli {
                command: Command::Check,
                files,
                dump_ast,
                dump_doc,
                deny_warnings,
                tier: Tier::Auto,
                program_args: Vec::new(),
                output: None,
                single_file: false,
                lang: lang.clone(),
            })
        }
        "run" => {
            let mut script: Option<PathBuf> = None;
            let mut program_args: Vec<String> = Vec::new();
            let mut tier = Tier::Auto;
            while let Some(argument) = args.next() {
                match argument.as_str() {
                    "--tier" => {
                        let Some(value) = args.next() else {
                            return Err("--tier requires a value".to_owned());
                        };
                        tier = match value.as_str() {
                            "interp" => Tier::Interp,
                            "jit" => Tier::Jit,
                            "auto" => Tier::Auto,
                            other => return Err(format!("unknown tier '{other}'")),
                        };
                    }
                    _ if script.is_none() => {
                        if argument.starts_with('-') {
                            return Err(format!("unknown flag '{argument}'"));
                        }
                        script = Some(PathBuf::from(&argument));
                        program_args.push(argument);
                    }
                    _ => program_args.push(argument),
                }
            }
            let Some(script) = script else {
                return Err("run requires a file".to_owned());
            };
            Ok(Cli {
                command: Command::Run,
                files: vec![script],
                dump_ast: false,
                dump_doc: false,
                deny_warnings: false,
                tier,
                program_args,
                output: None,
                single_file: false,
                lang: lang.clone(),
            })
        }
        "build" => {
            let mut file: Option<PathBuf> = None;
            let mut output = None;
            let mut single_file = false;
            while let Some(argument) = args.next() {
                match argument.as_str() {
                    "--output" => {
                        let Some(value) = args.next() else {
                            return Err("--output requires a value".to_owned());
                        };
                        output = Some(PathBuf::from(value));
                    }
                    "--single-file" => single_file = true,
                    _ if file.is_none() => file = Some(PathBuf::from(argument)),
                    _ => return Err(format!("unexpected argument '{argument}'")),
                }
            }
            Ok(Cli {
                command: Command::Build,
                files: file.into_iter().collect(),
                dump_ast: false,
                dump_doc: false,
                deny_warnings: false,
                tier: Tier::Auto,
                program_args: Vec::new(),
                output,
                single_file,
                lang,
            })
        }
        other if other.starts_with('-') => Err(format!("unknown flag '{other}'")),
        other => Err(format!(
            "unknown subcommand '{other}'\nhint: available subcommands: check, run, build"
        )),
    }
}

/// Returns the help text printed by `lumina --help`, in the active language.
pub fn help_text() -> String {
    let lang = lumina_diag::i18n::current_lang();
    let tr = |key: &str, fallback: &str| {
        lumina_diag::i18n::lookup(key, lang)
            .unwrap_or(fallback)
            .to_owned()
    };
    format!(
        "{title} v{version}\n\n\
         {usage}\n    lumina <SUBCOMMAND> [OPTIONS] [FILES...]\n\n\
         {subcommands_title}\n    check     {check}\n    run       {run}\n    build     {build}\n    explain   {explain} {explain_suffix}\n\n\
         {options_title}\n    --tier TIER   {tier}\n    --lang LANG   {lang_opt}\n    --dump-ast    {dump_ast}\n    --dump-doc    {dump_doc}\n    --deny-warnings {deny_warnings}\n    -h, --help    {help}\n    -V, --version {version_opt}\n\n\
         {examples}\n    lumina check example.lu\n    lumina run hello.lu\n    lumina check src/*.lu --dump-ast\n",
        title = tr("help.title", "Lumina compiler"),
        version = env!("CARGO_PKG_VERSION"),
        usage = tr("help.usage", "USAGE:"),
        subcommands_title = tr("help.subcommands_title", "SUBCOMMANDS:"),
        check = tr("help.subcommands.check", "Type-check source files without generating output"),
        run = tr("help.subcommands.run", "Compile and run a source file [args...]"),
        build = tr("help.subcommands.build", "Build a native executable from a source file"),
        explain = tr("help.subcommands.explain", "Show details for a diagnostic code"),
        explain_suffix = tr(
            "help.subcommands.explain_suffix",
            "(e.g. `lumina --explain LUM0304`)",
        ),
        options_title = tr("help.options_title", "OPTIONS:"),
        tier = tr("help.options.tier", "Execution tier for run: interp|jit|auto (default auto)"),
        lang_opt = tr("help.options.lang", "Language for diagnostics and help (e.g. zh-CN)"),
        dump_ast = tr("help.options.dump_ast", "Print parsed AST to stdout"),
        dump_doc = tr("help.options.dump_doc", "Print extracted documentation to stdout"),
        deny_warnings = tr("help.options.deny_warnings", "Treat warnings as errors"),
        help = tr("help.options.help", "Print this help"),
        version_opt = tr("help.options.version", "Print version"),
        examples = tr("help.examples", "EXAMPLES:"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Cli, String> {
        parse_args(arguments.iter().map(|value| (*value).to_owned()))
    }

    #[test]
    fn test_parse_check_one_file() {
        let cli = parse(&["check", "a.lu"]).unwrap();
        assert_eq!(cli.command, Command::Check);
        assert_eq!(cli.files, vec![PathBuf::from("a.lu")]);
        assert!(!cli.dump_ast);
    }

    #[test]
    fn test_parse_check_multi_files() {
        let cli = parse(&["check", "a.lu", "b.lu"]).unwrap();
        assert_eq!(
            cli.files,
            vec![PathBuf::from("a.lu"), PathBuf::from("b.lu")]
        );
    }

    #[test]
    fn test_parse_dump_ast() {
        let cli = parse(&["check", "a.lu", "--dump-ast"]).unwrap();
        assert!(cli.dump_ast);
    }

    #[test]
    fn test_parse_dump_ast_before_files() {
        let cli = parse(&["check", "--dump-ast", "a.lu"]).unwrap();
        assert!(cli.dump_ast);
        assert_eq!(cli.files, vec![PathBuf::from("a.lu")]);
    }

    #[test]
    fn test_parse_check_no_files() {
        assert!(parse(&["check"]).is_err());
    }

    #[test]
    fn test_parse_unknown_subcommand() {
        let message = parse(&["bogus", "a.lu"]).unwrap_err();
        assert!(message.contains("unknown subcommand"));
    }

    #[test]
    fn test_parse_run_defaults() {
        let cli = parse(&["run", "a.lu"]).unwrap();
        assert_eq!(cli.command, Command::Run);
        assert_eq!(cli.files, vec![PathBuf::from("a.lu")]);
        assert_eq!(cli.tier, Tier::Auto);
        assert_eq!(cli.program_args, vec!["a.lu"]);
    }

    #[test]
    fn test_parse_run_tier() {
        let cli = parse(&["run", "a.lu", "--tier", "interp"]).unwrap();
        assert_eq!(cli.tier, Tier::Interp);
        let cli = parse(&["run", "--tier", "jit", "a.lu"]).unwrap();
        assert_eq!(cli.tier, Tier::Jit);
        assert!(parse(&["run", "a.lu", "--tier", "bogus"]).is_err());
    }

    #[test]
    fn test_parse_run_with_args() {
        let cli = parse(&["run", "app.lu", "a", "b"]).unwrap();
        assert_eq!(cli.files, vec![PathBuf::from("app.lu")]);
        assert_eq!(cli.program_args, vec!["app.lu", "a", "b"]);
    }

    #[test]
    fn test_parse_run_no_args() {
        let cli = parse(&["run", "app.lu"]).unwrap();
        assert_eq!(cli.program_args, vec!["app.lu"]);
    }

    #[test]
    fn test_parse_run_tier_before() {
        let cli = parse(&["run", "--tier", "interp", "app.lu"]).unwrap();
        assert_eq!(cli.tier, Tier::Interp);
        assert_eq!(cli.program_args, vec!["app.lu"]);
    }

    #[test]
    fn test_parse_run_flag_after_file() {
        let cli = parse(&["run", "app.lu", "--foo"]).unwrap();
        assert_eq!(cli.program_args, vec!["app.lu", "--foo"]);
    }

    #[test]
    fn test_run_requires_file() {
        assert!(parse(&["run"]).is_err());
    }

    #[test]
    fn test_parse_unknown_flag() {
        let message = parse(&["check", "a.lu", "--verbose"]).unwrap_err();
        assert!(message.contains("unknown flag"));
    }

    #[test]
    fn test_parse_help() {
        for flag in ["--help", "-h", "help"] {
            assert_eq!(parse(&[flag]).unwrap().command, Command::Help);
        }
    }

    #[test]
    fn test_parse_version() {
        for flag in ["--version", "-V"] {
            assert_eq!(parse(&[flag]).unwrap().command, Command::Version);
        }
    }

    #[test]
    fn test_parse_no_args() {
        assert_eq!(parse(&[]).unwrap().command, Command::Help);
    }

    #[test]
    fn test_parse_explain_long() {
        let cli = parse(&["--explain", "LUM0304"]).unwrap();
        assert_eq!(
            cli.command,
            Command::Explain {
                code: "LUM0304".to_owned()
            }
        );
    }

    #[test]
    fn test_parse_explain_short() {
        let cli = parse(&["-e", "LUM0304"]).unwrap();
        assert_eq!(
            cli.command,
            Command::Explain {
                code: "LUM0304".to_owned()
            }
        );
    }

    #[test]
    fn test_parse_explain_no_dash() {
        let cli = parse(&["explain", "LUM0304"]).unwrap();
        assert_eq!(
            cli.command,
            Command::Explain {
                code: "LUM0304".to_owned()
            }
        );
    }

    #[test]
    fn test_parse_explain_missing_code() {
        assert!(parse(&["--explain"]).is_err());
    }

    #[test]
    fn test_parse_build_defaults() {
        let cli = parse(&["build", "app.lu"]).unwrap();
        assert_eq!(cli.command, Command::Build);
        assert_eq!(cli.files, vec![PathBuf::from("app.lu")]);
        assert_eq!(cli.output, None);
    }

    #[test]
    fn test_parse_build_output() {
        let cli = parse(&["build", "app.lu", "--output", "dist"]).unwrap();
        assert_eq!(cli.output, Some(PathBuf::from("dist")));
    }

    #[test]
    fn test_build_without_path_uses_project_mode() {
        let cli = parse(&["build"]).expect("build without path is valid project mode");
        assert_eq!(cli.command, Command::Build);
        assert!(cli.files.is_empty());
    }
}
