mod adb;
mod cli;
mod commands;

use clap::Parser;
use cli::Cli;

fn main() {
    let cli = Cli::parse();
    if let Err(err) = commands::execute(cli) {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}
