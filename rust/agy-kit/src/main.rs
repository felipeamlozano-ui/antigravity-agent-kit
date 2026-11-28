mod exec;
mod guard;
mod hud;
mod mem;
mod profile;
mod stats;
mod util;
mod watch;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "agy-kit", version, about = "Antigravity agent kit")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Hook PreToolUse (stdin/stdout JSON). Falha segura = allow.
    Guard,
    /// Memória local SQLite FTS5.
    Mem {
        #[arg(long, global = true, default_value = ".")]
        root: PathBuf,
        #[command(subcommand)]
        sub: mem::MemCmd,
    },
    /// Executa comando comprimindo a saída.
    Exec {
        #[arg(long, default_value_t = 400)]
        max_tokens: usize,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        cmd: Vec<String>,
    },
    /// Perfis MCP.
    Profile {
        #[command(subcommand)]
        sub: ProfileCmd,
    },
    /// Auditor matemático de cota.
    Stats {
        #[arg(long, default_value_t = 15000.0)]
        csys: f64,
        #[arg(long, default_value_t = 0.80)]
        alpha: f64,
        #[arg(long, default_value_t = 450.0)]
        out_tokens: f64,
        #[arg(long, default_value_t = 700.0)]
        result_tokens: f64,
        #[arg(long, default_value_t = 400.0)]
        presume: f64,
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },
    /// Daemon Win32 que monitora o Antigravity e gerencia o HUD.
    Watch {
        #[arg(long, default_value = "Antigravity.exe")]
        process: String,
        #[arg(long, default_value_t = 7432)]
        port: u16,
    },
    /// Painel web compacto em localhost.
    Hud {
        #[arg(long, default_value_t = 7432)]
        port: u16,
        #[arg(long, default_value_t = false)]
        open_app: bool,
    },
}

#[derive(Subcommand)]
enum ProfileCmd {
    Switch {
        name: String,
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },
}

fn main() {
    let cli = Cli::parse();
    let res = match cli.cmd {
        Cmd::Guard => {
            guard::run();
            Ok(())
        }
        Cmd::Mem { root, sub } => mem::run(&root, sub),
        Cmd::Exec { max_tokens, cmd } => exec::run(max_tokens, cmd),
        Cmd::Profile { sub } => match sub {
            ProfileCmd::Switch { name, target } => profile::switch(&name, &target),
        },
        Cmd::Stats { csys, alpha, out_tokens, result_tokens, presume, root } => {
            stats::run(csys, alpha, out_tokens, result_tokens, presume, &root)
        }
        Cmd::Watch { process, port } => watch::run(&process, port),
        Cmd::Hud { port, open_app } => hud::run_standalone(port, open_app),
    };
    if let Err(e) = res {
        eprintln!("erro: {e}");
        std::process::exit(2);
    }
}
