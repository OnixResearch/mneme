//! CLI arguments for the shared signed folder and Aspen Unix-socket transports.

mod aspen;

use super::*;

#[derive(Subcommand)]
// Every parsed exchange subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Export this workspace's authored records to its device directory.
    Export(ExportArgs),
    /// Import every trusted peer bundle, applying deletion barriers first.
    Import(ImportArgs),
    /// Trust one peer's public key; this never accepts a key from a bundle.
    Trust(TrustArgs),
    /// Export signed bundles and asset chunks and push them over an Aspen node Unix socket.
    AspenPush(AspenPushArgs),
    /// Pull peer signed bundles and asset chunks from an Aspen node Unix socket and import them.
    AspenPull(AspenPullArgs),
    /// Run a bounded local Aspen exchange Unix-socket relay backed by a directory store.
    AspenServe(AspenServeArgs),
}

#[derive(clap::Args)]
pub(crate) struct ExportArgs {
    /// Workspace root, normally the vault's `.mneme` directory.
    root: std::path::PathBuf,
    /// Shared exchange folder synchronized between devices.
    folder: std::path::PathBuf,
    /// Stable device identity used for the exchange directory.
    #[arg(long)]
    device: String,
    /// A scope to share, as class:local; repeat for several. Records in
    /// other scopes stay on this device.
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct ImportArgs {
    /// Workspace root, normally the vault's `.mneme` directory.
    root: std::path::PathBuf,
    /// Shared exchange folder synchronized between devices.
    folder: std::path::PathBuf,
    /// This device identity; its own directory is not imported.
    #[arg(long)]
    device: String,
    /// Local coordinator attribution for imported records.
    #[arg(long, default_value = "local-operator")]
    actor: String,
}

#[derive(clap::Args)]
pub(crate) struct TrustArgs {
    /// Stable issuer identity shown by the peer's export command.
    #[arg(long)]
    issuer: String,
    /// 32-byte Ed25519 public key as 64 hexadecimal digits.
    #[arg(long)]
    public_key: String,
    /// A scope accepted from this peer, as class:local; repeat for
    /// several. A bundle carrying any other scope is refused.
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenPushArgs {
    root: std::path::PathBuf,
    #[arg(long)]
    socket: std::path::PathBuf,
    #[arg(long)]
    device: String,
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
    #[arg(long = "authority-ref")]
    authority_refs: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenPullArgs {
    root: std::path::PathBuf,
    #[arg(long)]
    socket: std::path::PathBuf,
    #[arg(long)]
    device: String,
    #[arg(long, default_value = "local-operator")]
    actor: String,
    #[arg(long = "authority-ref")]
    authority_refs: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenServeArgs {
    #[arg(long)]
    socket: std::path::PathBuf,
    #[arg(long)]
    store: std::path::PathBuf,
    /// Stop after serving this many requests (omitted = run until interrupted).
    #[arg(long)]
    max_requests: Option<usize>,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    let config =
        mneme_desktop::notes::exchange::configuration_directory().map_err(exchange_error)?;
    let report = match command {
        Command::Export(args) => export_report(&config, &args)?,
        Command::Import(args) => import_report(&config, &args)?,
        Command::Trust(args) => trust_report(&config, &args)?,
        Command::AspenPush(args) => aspen_push_report(&config, &args)?,
        Command::AspenPull(args) => aspen_pull_report(&config, &args)?,
        Command::AspenServe(args) => aspen_serve_report(&args)?,
    };
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn exchange_error(error: mneme_desktop::notes::exchange::Error) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn parse_scopes(
    texts: &[String],
) -> Result<std::collections::BTreeSet<mneme_core::ScopeId>, crate::CliError> {
    texts
        .iter()
        .map(|text| crate::parse_scope_id(text))
        .collect()
}

fn export_report(
    config: &std::path::Path,
    args: &ExportArgs,
) -> Result<serde_json::Value, crate::CliError> {
    let scopes = parse_scopes(&args.scopes)?;
    mneme_desktop::notes::exchange::export(config, &args.root, &args.folder, &args.device, &scopes)
        .map_err(exchange_error)
}

fn import_report(
    config: &std::path::Path,
    args: &ImportArgs,
) -> Result<serde_json::Value, crate::CliError> {
    mneme_desktop::notes::exchange::import(
        config,
        &args.root,
        &args.folder,
        &args.device,
        &args.actor,
    )
    .map_err(exchange_error)
}

fn trust_report(
    config: &std::path::Path,
    args: &TrustArgs,
) -> Result<serde_json::Value, crate::CliError> {
    let scopes = parse_scopes(&args.scopes)?;
    mneme_desktop::notes::exchange::trust(config, &args.issuer, &args.public_key, scopes)
        .map_err(exchange_error)
}

fn aspen_push_report(
    config: &std::path::Path,
    args: &AspenPushArgs,
) -> Result<serde_json::Value, crate::CliError> {
    let scopes = parse_scopes(&args.scopes)?;
    aspen::push(aspen::PushOptions {
        config,
        root: &args.root,
        socket: &args.socket,
        device: &args.device,
        scopes: &scopes,
        authority_refs: &args.authority_refs,
    })
}

fn aspen_pull_report(
    config: &std::path::Path,
    args: &AspenPullArgs,
) -> Result<serde_json::Value, crate::CliError> {
    aspen::pull(aspen::PullOptions {
        config,
        root: &args.root,
        socket: &args.socket,
        device: &args.device,
        actor: &args.actor,
        authority_refs: &args.authority_refs,
    })
}

fn aspen_serve_report(args: &AspenServeArgs) -> Result<serde_json::Value, crate::CliError> {
    aspen::serve(&args.socket, &args.store, args.max_requests)
}
