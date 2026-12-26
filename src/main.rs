//! `zez`, the command line of Zeezou.

#[cfg(not(windows))]
compile_error!("zez v0.1 supports Windows only. Linux is planned for v0.4.");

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
        /// name@version, where name is mysql, php, or nginx
        package: String,
    },
    /// Start MySQL, PHP, and Nginx in the background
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
        Command::Use { package } => {
            let (name, wanted) = package.split_once('@').context("write it as name@version, such as php@8.3")?;
            let version = services::use_version(&layout, name, wanted)?;
            println!("Using {name} {version}.");
            if daemon::is_running(&layout) {
                println!("Run zez stop, then zez start, to apply it.");
            }
        }
        Command::Start => {
            let state = daemon::start(&layout)?;
            print_services(&state);
            println!("\nSite: {}", state.url);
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
                if !state.url.is_empty() {
                    println!("\nSite: {}", state.url);
                }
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
        println!("{:<6} {:<10} port {:<5} {status}", s.name, s.version, s.port);
    }
}
