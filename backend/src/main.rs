use clap::{Parser, Subcommand};
#[cfg(debug_assertions)]
use dotenvy::dotenv;

#[derive(Parser)]
struct Cli {
  #[command(subcommand)]
  command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
  /// Run the web server and, with K8S_ENABLED, the operator (default)
  Serve,
  /// Print the Kubernetes CRDs as a manifest for `kubectl apply -f -`
  Crds {
    /// Apply the CRDs to the current cluster instead of printing them
    #[clap(long)]
    apply: bool,
  },
}

#[tokio::main]
async fn main() {
  #[cfg(debug_assertions)]
  dotenv().ok();

  match Cli::parse().command.unwrap_or(Command::Serve) {
    Command::Serve => backend::serve().await,
    Command::Crds { apply } => {
      centaurus::logging::init_logging_stderr(tracing::level_filters::LevelFilter::INFO);
      if let Err(e) = backend::k8s::crds(apply).await {
        eprintln!("Failed to handle CRDs: {}", e.error);
        std::process::exit(1);
      }
    }
  }
}
