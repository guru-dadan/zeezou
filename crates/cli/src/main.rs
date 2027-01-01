//! `zez`, the command line of ZeeZou.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use zeezou_core::daemon::ServiceStatus;
use zeezou_core::layout::Layout;
use zeezou_core::{daemon, db, install, services, sys, terminal, update};

#[derive(Parser)]
#[command(name = "zez", version, about = "ZeeZou: your dev stack, unzipped and ready.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Download, verify, and extract packages, for example: zez install php@8.4 nginx mysql
    Install {
        #[arg(required = true)]
        packages: Vec<String>,
    },
    /// Choose the version to run, for example: zez use mysql@9.7
    Use {
        /// name@version, where name is a package such as mysql, php, or redis. Use @default to undo a choice.
        package: String,
        /// Choose the PHP or MySQL version of one site only
        #[arg(long)]
        site: Option<String>,
    },
    /// Install newer versions of the packages that are installed. Sites and data are never touched.
    Update {
        /// Only these packages, such as php or mysql
        packages: Vec<String>,
        /// Only list what would be installed
        #[arg(long)]
        check: bool,
    },
    /// Move databases between MySQL series with a SQL file
    Db {
        #[command(subcommand)]
        command: DbCommand,
    },
    /// Start MySQL, PHP, Nginx, and Mailpit in the background, or only the services that are named
    Start {
        /// Such as php, mysql-9.7, or nginx. Without a name, every service starts.
        services: Vec<String>,
    },
    /// Shut the services down, or only the services that are named
    Stop {
        /// Such as php, mysql-9.7, or nginx. Without a name, every service stops, and so does ZeeZou.
        services: Vec<String>,
    },
    /// Open a terminal with PHP, MySQL, and the other programs of ZeeZou on its PATH. Nothing else is changed.
    Terminal {
        /// Use the PHP and MySQL of this site, and start in its folder
        site: Option<String>,
        /// Only print what the terminal would use
        #[arg(long)]
        show: bool,
    },
    /// Show what is running
    Status,
    #[command(hide = true)]
    Daemon {
        /// Start no service until one is asked for
        #[arg(long)]
        idle: bool,
    },
}

#[derive(Subcommand)]
enum DbCommand {
    /// Save your databases of one MySQL series to a SQL file. Users and passwords are not included.
    Export {
        /// Where to write it. By default a new file in data/exports/
        file: Option<PathBuf>,
        /// The MySQL series, such as 8.4. By default the one that is in use
        #[arg(long)]
        series: Option<String>,
    },
    /// Load a SQL file into one MySQL series. A table that exists is never replaced.
    Import {
        file: PathBuf,
        /// The MySQL series, such as 9.7. By default the one that is in use
        #[arg(long)]
        series: Option<String>,
    },
}

fn main() {
    if let Err(e) = run(Cli::parse().command) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(command: Command) -> Result<()> {
    let layout = Layout::discover()?;
    match command {
        Command::Install { packages } => {
            layout.create_dirs()?;
            for package in packages {
                install::install(&layout, &package)?;
            }
        }
        Command::Use { package, site } => {
            let (name, wanted) = package.split_once('@').context("write it as name@version, such as php@8.3")?;
            let version = services::use_version(&layout, name, wanted, site.as_deref())?;
            match site {
                Some(site) => println!("Site {site} uses {name} {version}."),
                None => println!("Using {name} {version}."),
            }
            if daemon::is_running(&layout) {
                println!("Run zez stop, then zez start, to apply it.");
            }
        }
        Command::Terminal { site, show } => {
            if show {
                let setup = terminal::setup(&layout, site.as_deref())?;
                println!("Starts in {}", setup.dir.display());
                for dir in &setup.path {
                    println!("PATH   {}", dir.display());
                }
                for (name, value) in &setup.env {
                    println!("{name}={}", value.display());
                }
            } else {
                terminal::open(&layout, site.as_deref())?;
            }
        }
        Command::Update { packages, check } => update::update(&layout, &packages, check)?,
        Command::Db { command } => match command {
            DbCommand::Export { file, series } => {
                db::export(&layout, series.as_deref(), file)?;
            }
            DbCommand::Import { file, series } => db::import(&layout, &file, series.as_deref())?,
        },
        Command::Start { services } => {
            let exe = std::env::current_exe()?;
            let state = if services.is_empty() {
                daemon::start(&layout, &exe)?
            } else {
                let started = daemon::start_services(&layout, &exe, &services)?;
                if started.is_empty() {
                    println!("Already running.");
                } else {
                    println!("Started {}.", started.join(", "));
                }
                daemon::read_state(&layout).context("ZeeZou stopped")?
            };
            print_services(&state);
            print_sites(&state);
            for s in state.services.iter().filter(|s| !s.password_file.is_empty() && s.status == ServiceStatus::Running)
            {
                println!("{} {} password: see {}", s.name, s.version, s.password_file);
            }
        }
        Command::Stop { services } => {
            if services.is_empty() {
                if daemon::stop(&layout)? {
                    println!("Stopped.");
                } else {
                    println!("ZeeZou is not running.");
                }
            } else {
                let stopped = daemon::stop_services(&layout, &services)?;
                if stopped.is_empty() {
                    println!("Nothing to stop.");
                } else {
                    println!("Stopped {}.", stopped.join(", "));
                }
            }
        }
        Command::Status => match daemon::read_state(&layout).filter(|_| daemon::is_running(&layout)) {
            Some(state) => {
                print_services(&state);
                print_sites(&state);
            }
            None => println!("ZeeZou is stopped."),
        },
        Command::Daemon { idle } => daemon::run(&layout, idle)?,
    }
    Ok(())
}

fn print_services(state: &daemon::State) {
    let listening = sys::listeners();
    for s in &state.services {
        let status = match s.status {
            ServiceStatus::Stopped => "stopped",
            ServiceStatus::Running if listening.iter().any(|(port, _)| *port == s.port) => "running",
            ServiceStatus::Running => "NOT RUNNING",
        };
        println!("{:<10} {:<10} port {:<5} {status:<12} {}", s.name, s.version, s.port, s.id);
    }
}

fn print_sites(state: &daemon::State) {
    if !state.sites.is_empty() {
        println!("\nSites:");
        let width = state.sites.iter().map(|s| s.url.len()).max().unwrap_or(0);
        for site in &state.sites {
            println!("  {:<width$}  PHP {}  MySQL {}", site.url, site.php, site.mysql);
        }
    }
    for note in &state.notes {
        println!("\n{note}");
    }
    if !state.mail_url.is_empty() {
        println!("\nCaught email: {}", state.mail_url);
    }
    if !state.skipped.is_empty() {
        println!("\nNot served (use only a-z, 0-9, and - in folder names): {}", state.skipped.join(", "));
    }
}
