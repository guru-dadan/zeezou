//! `zez`, the command line of Zeezou.

#[cfg(not(windows))]
compile_error!("zez supports Windows only for now. Linux is planned for v0.4.");

mod daemon;
mod install;
mod layout;
mod manifest;
mod services;
mod win;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use crate::layout::Layout;

#[derive(Parser)]
#[command(name = "zez", version, about = "Zeezou: your dev stack, unzipped and ready.")]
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
        /// name@version, where name is mysql, php, nginx, or mailpit. Use @default to undo a choice.
        package: String,
        /// Choose the PHP version of one site only
        #[arg(long)]
        site: Option<String>,
    },
    /// Start MySQL, PHP, Nginx, and Mailpit in the background
    Start,
    /// Shut the services down
    Stop,
    /// Show what is running
    Status,
    #[command(hide = true)]
    Daemon,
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
        Command::Start => {
            let state = daemon::start(&layout)?;
            print_services(&state);
            print_sites(&state);
            println!("MySQL password: see {}", state.mysql_client);
        }
        Command::Stop => {
            if daemon::stop(&layout)? {
                println!("Stopped.");
            } else {
                println!("Zeezou is not running.");
            }
        }
        Command::Status => match daemon::read_state(&layout).filter(|_| daemon::is_running(&layout)) {
            Some(state) => {
                print_services(&state);
                print_sites(&state);
            }
            None => println!("Zeezou is stopped."),
        },
        Command::Daemon => daemon::run(&layout)?,
    }
    Ok(())
}

fn print_services(state: &daemon::State) {
    let listening = win::listeners();
    for s in &state.services {
        let status = if listening.iter().any(|(port, _)| *port == s.port) { "running" } else { "NOT RUNNING" };
        println!("{:<7} {:<10} port {:<5} {status}", s.name, s.version, s.port);
    }
}

fn print_sites(state: &daemon::State) {
    if !state.sites.is_empty() {
        println!("\nSites:");
        let width = state.sites.iter().map(|s| s.url.len()).max().unwrap_or(0);
        for site in &state.sites {
            println!("  {:<width$}  PHP {}", site.url, site.php);
        }
    }
    if !state.mail_url.is_empty() {
        println!("\nCaught email: {}", state.mail_url);
    }
    if !state.skipped.is_empty() {
        println!("\nNot served (use only a-z, 0-9, and - in folder names): {}", state.skipped.join(", "));
    }
}
