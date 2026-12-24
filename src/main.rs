use bunt::termcolor::{ColorChoice, StandardStream};
use clap::{Arg, ArgAction, ArgMatches, Command};

fn main() {
    let matches = Command::new("Doctave")
        .version(env!("CARGO_PKG_VERSION"))
        .about(
            "An opinionated static site generator designed specifically \
               for technical documentation.",
        )
        .arg(
            Arg::new("no-color")
                .long("no-color")
                .help("Disable terminal color output")
                .global(true)
                .action(ArgAction::SetTrue),
        )
        .subcommand(
            Command::new("init")
                .about("Initialize a new project (start here!)")
                .arg(
                    Arg::new("docs-dir")
                        .long("docs-dir")
                        .help(
                            "An optional custom root directory for your documentation. (Defaults to docs/)",
                        )
                        .action(ArgAction::Set),
                ),
        )
        .subcommand(
            Command::new("build")
                .about("Builds your site from the project's Markdown files")
                .arg(
                    Arg::new("release")
                        .long("release")
                        .help("Build the site in release mode")
                        .action(ArgAction::SetTrue),
                )
                .arg(
                    Arg::new("allow-failed-checks")
                        .long("allow-failed-checks")
                        .help("Don't return an error if there are failed checks")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new("serve")
                .about(
                    "Starts a live reloading development server to serve your documentation site",
                )
                .arg(
                    Arg::new("port")
                        .long("port")
                        .short('p')
                        .action(ArgAction::Set)
                        .value_name("PORT")
                        .help(
                            "Port used to serve the documentation site. \
                             Must be a positive integer.",
                        )
                        .value_parser(clap::value_parser!(u32)),
                ),
        )
        .get_matches();

    let result = match matches.subcommand() {
        Some(("init", cmd)) => init(cmd),
        Some(("build", cmd)) => build(cmd),
        Some(("serve", cmd)) => serve(cmd),
        _ => Ok(()),
    };

    let mut out = if matches.get_flag("no-color") {
        StandardStream::stdout(ColorChoice::Never)
    } else {
        StandardStream::stdout(ColorChoice::Auto)
    };

    if let Err(e) = result {
        bunt::writeln!(out, "{$red}ERROR:{/$} {}", e).unwrap();
        std::process::exit(1);
    }
}

fn init(cmd: &ArgMatches) -> doctave::Result<()> {
    let root_dir = std::env::current_dir().expect("Unable to determine current directory");
    let doc_root = cmd.get_one::<String>("docs-dir").cloned();
    doctave::InitCommand::run(root_dir, !cmd.get_flag("no-color"), doc_root)
}

fn build(cmd: &ArgMatches) -> doctave::Result<()> {
    let project_dir = doctave::config::project_root().unwrap_or_else(|| {
        println!("Could not find a doctave project in this directory, or its parents.");
        std::process::exit(1);
    });

    let mut config = doctave::Config::load(&project_dir)?;
    if cmd.get_flag("release") {
        config.set_build_mode(doctave::BuildMode::Release);
    }

    if cmd.get_flag("no-color") {
        config.disable_colors();
    }

    if cmd.get_flag("allow-failed-checks") {
        config.set_allow_failed_checks();
    }

    doctave::BuildCommand::run(config)
}

fn serve(cmd: &ArgMatches) -> doctave::Result<()> {
    let project_dir = doctave::config::project_root().unwrap_or_else(|| {
        println!("Could not find a doctave project in this directory, or its parents.");
        std::process::exit(1);
    });

    let mut options = doctave::ServeOptions::default();
    let mut config = doctave::Config::load(&project_dir)?;

    if let Some(p) = cmd.get_one::<u32>("port") {
        options.port = Some(*p);
    }

    if cmd.get_flag("no-color") {
        config.disable_colors();
    }

    doctave::ServeCommand::run(options, config)
}