//! CLI arguments for the shared signed folder and Aspen Unix-socket transports,
//! plus the Aspen query, curator, and barrier RPC clients.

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
    /// Initialize a new relay store (an absent or empty directory) once,
    /// before the first `aspen-serve`; serving never initializes a store.
    AspenInitStore(AspenInitStoreArgs),
    /// Run a bounded local Aspen Unix-socket relay backed by a directory store,
    /// optionally answering query RPC against one workspace.
    AspenServe(AspenServeArgs),
    /// Bounded read-only lexical recall on a relay's workspace in one granted scope.
    AspenRecall(AspenRecallArgs),
    /// Bounded read-only Datalog query on a relay's workspace in one granted scope.
    AspenQuery(AspenQueryArgs),
    /// Dispatch revision-pinned, idempotent relation curation on a relay's workspace.
    AspenCurate(AspenCurateArgs),
    /// Publish (with `--workspace`, or an exact-head `--generation`) or
    /// inspect one scope's barrier.
    AspenBarrier(AspenBarrierArgs),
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
pub(crate) struct AspenInitStoreArgs {
    #[arg(long)]
    store: std::path::PathBuf,
}

#[derive(clap::Args)]
pub(crate) struct AspenServeArgs {
    #[arg(long)]
    socket: std::path::PathBuf,
    /// A store created by `aspen-init-store`; a missing or lost store is
    /// refused, never re-initialized.
    #[arg(long)]
    store: std::path::PathBuf,
    /// Stop after serving this many requests (omitted = run until interrupted).
    #[arg(long)]
    max_requests: Option<usize>,
    /// Workspace answering recall, Datalog, and curator requests.
    #[arg(long)]
    workspace: Option<std::path::PathBuf>,
    /// A grant `ref=<authority>;uid=<n|relay>;ops=<op,…>;scopes=<scope,…>`
    /// binding an authority reference to the peer user (`SO_PEERCRED`), the
    /// operations (or groups push, pull, query, curate, barrier) and the scopes
    /// it may use; repeat for several. Without grants every request but
    /// `health` is refused, unless legacy exchange is enabled.
    #[arg(long = "grant")]
    grants: Vec<String>,
    /// `device=<64 hex>`: an exchange public key whose bundle manifests this
    /// relay verifies; repeat for several. Granted (scoped) exchange admits
    /// and serves only bundles a currently configured key verified.
    /// A bundle verified under a key no longer configured for its device is
    /// revoked for every peer, legacy exchange included. The relay proves the
    /// declared head's place in the workspace history, not that the bundle's
    /// records belong to that head's snapshot: until mneme-core's
    /// `SignedBundle` commits to the workspace head, that binding is the
    /// trusted device key's signed manifest, so retention correctness of
    /// bundle contents relies on trusting that signer.
    #[arg(long = "trusted-peer")]
    trusted_peers: Vec<String>,
    /// Admit exchange operations (never query RPC) that present no authority
    /// reference, from any local peer, for every scope. Never-verified
    /// bundles are served this way only while no barrier exists; revoked
    /// bundles never are.
    #[arg(long)]
    legacy_unauthenticated_exchange: bool,
}

/// The socket, scope, and authority every query RPC client names.
#[derive(clap::Args)]
pub(crate) struct AspenTarget {
    #[arg(long)]
    socket: std::path::PathBuf,
    /// The one scope this request reads or coordinates, as class:local.
    #[arg(long)]
    scope: String,
    #[arg(long = "authority-ref", required = true)]
    authority_refs: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenRecallArgs {
    #[command(flatten)]
    target: AspenTarget,
    #[arg(long)]
    query: String,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    max_bytes: Option<u32>,
    /// Workspace revision to pin; defaults to the relay workspace head.
    #[arg(long)]
    revision: Option<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenQueryArgs {
    #[command(flatten)]
    target: AspenTarget,
    /// Rule bundle document (tagged or plain JSON), sent inline.
    #[arg(long)]
    rules: std::path::PathBuf,
    #[arg(long)]
    relation: String,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    max_work: Option<u64>,
    #[arg(long)]
    max_rows: Option<u32>,
    #[arg(long)]
    timeout_ms: Option<u64>,
    /// Workspace revision to pin; defaults to the relay workspace head.
    #[arg(long)]
    revision: Option<String>,
}

#[derive(clap::Args)]
pub(crate) struct AspenCurateArgs {
    #[command(flatten)]
    target: AspenTarget,
    #[arg(long)]
    timeout_ms: Option<u64>,
}

#[derive(clap::Args)]
pub(crate) struct AspenBarrierArgs {
    #[command(flatten)]
    target: AspenTarget,
    /// Publish this workspace's eligibility generation, head digest and
    /// history lineage, with the proof that it descends from the recorded
    /// barrier.
    #[arg(long, conflicts_with = "generation")]
    workspace: Option<std::path::PathBuf>,
    /// Publish an explicit eligibility generation (requires `--head-digest`).
    /// Such a barrier carries no lineage: only its exact head is eligible,
    /// and it cannot later advance.
    #[arg(long, requires = "head_digest")]
    generation: Option<u64>,
    #[arg(long, requires = "generation")]
    head_digest: Option<String>,
}

const MAX_RULES_FILE_BYTES: u64 = 1024 * 1024;

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    let report = match command {
        Command::Export(args) => export_report(&configuration()?, &args)?,
        Command::Import(args) => import_report(&configuration()?, &args)?,
        Command::Trust(args) => trust_report(&configuration()?, &args)?,
        Command::AspenPush(args) => aspen_push_report(&configuration()?, &args)?,
        Command::AspenPull(args) => aspen_pull_report(&configuration()?, &args)?,
        Command::AspenInitStore(args) => aspen::init_store(&args.store)?,
        Command::AspenServe(args) => aspen_serve_report(&args)?,
        Command::AspenRecall(args) => aspen_recall_report(args)?,
        Command::AspenQuery(args) => aspen_query_report(args)?,
        Command::AspenCurate(args) => aspen_curate_report(args)?,
        Command::AspenBarrier(args) => aspen_barrier_report(args)?,
    };
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// This device's exchange configuration directory (keys and trust).
fn configuration() -> Result<std::path::PathBuf, crate::CliError> {
    mneme_desktop::notes::exchange::configuration_directory().map_err(exchange_error)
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
    aspen::serve(aspen::ServeOptions {
        socket: &args.socket,
        store: &args.store,
        max_requests: args.max_requests,
        workspace: args.workspace.as_deref(),
        grants: &args.grants,
        trusted_peers: &args.trusted_peers,
        legacy_exchange: args.legacy_unauthenticated_exchange,
    })
}

fn query_request(op: &str, target: &AspenTarget) -> aspen::rpc::QueryRequest {
    aspen::rpc::QueryRequest::new(op, target.scope.clone(), &target.authority_refs)
}

fn aspen_recall_report(args: AspenRecallArgs) -> Result<serde_json::Value, crate::CliError> {
    let mut request = query_request("recall-lexical", &args.target);
    request.query = Some(args.query);
    request.limit = args.limit;
    request.max_bytes = args.max_bytes;
    request.revision = args.revision;
    aspen::rpc::call(&args.target.socket, &request)
}

fn aspen_query_report(args: AspenQueryArgs) -> Result<serde_json::Value, crate::CliError> {
    let mut request = query_request("query-datalog", &args.target);
    request.rules_json = Some(read_rules(&args.rules)?);
    request.relation = Some(args.relation);
    request.limit = args.limit;
    request.max_work = args.max_work;
    request.max_rows = args.max_rows;
    request.timeout_ms = args.timeout_ms;
    request.revision = args.revision;
    aspen::rpc::call(&args.target.socket, &request)
}

fn read_rules(path: &std::path::Path) -> Result<serde_json::Value, crate::CliError> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)
        .map_err(|error| crate::CliError::Message(format!("rules {}: {error}", path.display())))?;
    let mut text = String::new();
    file.take(MAX_RULES_FILE_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|error| crate::CliError::Message(format!("rules {}: {error}", path.display())))?;
    let length_bytes = u64::try_from(text.len())
        .map_err(|error| crate::CliError::Message(format!("rules {}: {error}", path.display())))?;
    if length_bytes > MAX_RULES_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "rules {} exceed {MAX_RULES_FILE_BYTES} bytes",
            path.display()
        )));
    }
    serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("rules {}: {error}", path.display())))
}

fn aspen_curate_report(args: AspenCurateArgs) -> Result<serde_json::Value, crate::CliError> {
    let mut request = query_request("dispatch-curator", &args.target);
    request.timeout_ms = args.timeout_ms;
    aspen::rpc::call(&args.target.socket, &request)
}

fn aspen_barrier_report(args: AspenBarrierArgs) -> Result<serde_json::Value, crate::CliError> {
    match (&args.workspace, args.generation, &args.head_digest) {
        (Some(root), _, _) => aspen::publish_barrier(
            &args.target.socket,
            &args.target.scope,
            &args.target.authority_refs,
            root,
        ),
        (None, Some(generation), Some(digest)) => {
            let mut request = query_request("put-barrier", &args.target);
            request.eligibility_generation = Some(generation);
            request.head_digest = Some(digest.clone());
            aspen::rpc::call(&args.target.socket, &request)
        }
        _ => aspen::rpc::call(
            &args.target.socket,
            &query_request("get-barrier", &args.target),
        ),
    }
}
