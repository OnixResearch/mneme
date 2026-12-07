//! `mnemed`: the persistent multi-client Mneme daemon (issue #174).
//!
//! The same daemon source backs `mneme daemon serve|status|proxy`; this binary
//! exists so a service manager can run the daemon without the full CLI name.

#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

#[path = "../daemoncmd.rs"]
mod daemoncmd;

#[derive(clap::Parser)]
#[command(
    name = "mnemed",
    version,
    about = "Persistent multi-client Mneme daemon with warm caches and MCP transports"
)]
struct Cli {
    #[command(subcommand)]
    command: daemoncmd::Command,
}

fn main() -> std::process::ExitCode {
    let cli = <Cli as clap::Parser>::parse();
    match daemoncmd::run(cli.command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("mnemed: {error}");
            std::process::ExitCode::from(2)
        }
    }
}
