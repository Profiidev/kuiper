use std::io::IsTerminal;

use clap::Parser;

use crate::{cli::Cli, ui::Ui};

mod api;
mod auth;
mod cli;
mod config;
mod deploy;
mod docker;
mod prompt;
mod registry;
mod ui;
mod wait;

#[tokio::main]
async fn main() {
  let ui = Ui {
    tty: std::io::stdin().is_terminal() && std::io::stderr().is_terminal(),
  };
  let code = match Cli::parse().run(ui).await {
    Ok(()) => 0,
    Err(e) => {
      eprintln!("Error: {e}");
      1
    }
  };
  // a blocking stdin read of the login would keep the runtime alive
  std::process::exit(code);
}
