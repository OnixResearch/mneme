//! Persistent multi-client daemon (`mnemed`, issue #174).
//!
//! One process keeps one hot [`coordinator::Daemon`] per workspace root:
//! warm read results keyed by the authoritative state (revision, eligibility
//! generation, restore gate and a custody digest over suppressions and key
//! punctures), scope and request, held as encoded bytes and bound to a
//! complete manifest of the payload and key-tree files that is captured again
//! for every warm hit (content reads of encrypted scopes are always computed,
//! never cached), a shared verified-record cache, concurrent
//! readers over SQLite WAL, and one serialized writer so concurrent clients
//! never contend for the SQLite write lock. Every read takes the workspace
//! eligibility guard first and then observes that state on a handle opened
//! under it, a pending restore is refused before any cached content is
//! considered, any change clears the warm state and enqueues its invalidation
//! to subscribers before a read at the new state is answered, an answer whose
//! final custody check moved or failed is discarded and retried, and the
//! guard is held until the answer has been written (within a deadline on
//! every transport), so a forget cannot commit while an older answer is in
//! flight.
//!
//! Transports: a private Unix socket (default), an optional bearer-token
//! loopback Streamable HTTP MCP endpoint, and a thin stdio MCP proxy. The
//! module is self-contained (it names no `crate::` item) so that the `mneme`
//! binary (`mneme daemon …`) and the standalone `mnemed` binary compile the
//! same source. The engine-facing modules (coordinator, warm cache, payload
//! manifest, events) live under `daemoncmd/engine/` and the transports under
//! `daemoncmd/transport/`; all are siblings of one another in this module.

#[path = "daemoncmd/engine/cache.rs"]
mod cache;
#[path = "daemoncmd/transport/capability.rs"]
mod capability;
#[path = "daemoncmd/transport/context.rs"]
mod context;
#[path = "daemoncmd/engine/coordinator.rs"]
mod coordinator;
#[path = "daemoncmd/engine/events.rs"]
mod events;
#[path = "daemoncmd/transport/http.rs"]
mod http;
#[path = "daemoncmd/transport/iroh.rs"]
mod iroh;
#[path = "daemoncmd/transport/mcp.rs"]
mod mcp;
#[path = "daemoncmd/engine/payloads.rs"]
mod payloads;
#[path = "daemoncmd/transport/protocol.rs"]
mod protocol;
#[path = "daemoncmd/transport/proxy.rs"]
mod proxy;
#[path = "daemoncmd/transport/recall.rs"]
mod recall;
#[path = "daemoncmd/transport/server.rs"]
mod server;
#[path = "daemoncmd/transport/wire.rs"]
mod wire;

/// Daemon subcommands shared by `mneme daemon` and `mnemed`.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Serve the workspace named by a session over a private Unix socket and,
    /// optionally, an authenticated loopback Streamable HTTP MCP endpoint.
    Serve(ServeArgs),
    /// Print the running daemon's revision, generation and cache counters.
    Status(StatusArgs),
    /// Forward stdio JSON-RPC MCP to the running daemon within one scope.
    Proxy(ProxyArgs),
    /// Connect to a remote `mnemed` over Iroh QUIC (`/mneme/mcp-http/1`).
    Iroh {
        #[command(subcommand)]
        command: IrohCommand,
    },
}

/// Remote Iroh QUIC MCP client subcommands.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum IrohCommand {
    /// Query `GET /health` on a remote `mnemed` over Iroh QUIC.
    Health(IrohTargetArgs),
    /// Invoke one MCP tool or raw JSON-RPC 2.0 request over Iroh QUIC `POST /mcp`.
    Call(IrohCallArgs),
    /// Forward stdio JSON-RPC MCP lines to a remote `mnemed` over Iroh QUIC.
    Proxy(IrohTargetArgs),
}

/// Shared addressing, identity, capability, and relay options for `daemon iroh`.
#[derive(clap::Args)]
pub(crate) struct IrohTargetArgs {
    /// Encoded endpoint ticket (`mneme-iroh-v1:...`) announced by `mnemed`.
    #[arg(long)]
    ticket: Option<String>,
    /// Remote `mnemed` Ed25519 `EndpointId`.
    #[arg(long)]
    peer: Option<String>,
    /// Direct UDP socket address(es) for `--peer` (repeatable).
    #[arg(long = "peer-addr")]
    peer_addrs: Vec<std::net::SocketAddr>,
    /// Explicit relay URL(s) for `--peer` (repeatable).
    #[arg(long = "peer-relay")]
    peer_relays: Vec<String>,
    /// Sync state directory holding `identity.key`.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Explicit Ed25519 secret key file (overrides `--state-dir`).
    #[arg(long)]
    identity: Option<std::path::PathBuf>,
    /// Path to a signed `mneme_sync::CapabilityToken` JSON file.
    #[arg(long)]
    capability: Option<std::path::PathBuf>,
    /// Relay policy for the client endpoint (`disabled`, `private-only`, `default`).
    #[arg(long = "relay-mode", value_enum, default_value_t = iroh::policy::RelayModeArg::Disabled)]
    relay_mode: iroh::policy::RelayModeArg,
    /// Allowlisted private relay URL(s) when `--relay-mode private-only` is set.
    #[arg(long = "relay-url")]
    relay_urls: Vec<String>,
    /// Local UDP bind address(es) for the client endpoint (repeatable).
    #[arg(long)]
    bind: Vec<std::net::SocketAddr>,
    /// Per-stream I/O timeout in milliseconds (defaults to 15000).
    #[arg(long)]
    timeout_ms: Option<u64>,
}

/// Options for `daemon iroh call`.
#[derive(clap::Args)]
pub(crate) struct IrohCallArgs {
    #[command(flatten)]
    target: IrohTargetArgs,
    /// MCP tool name to invoke (`mneme_recall`, `mneme_compile_context`, `mneme_command`, `mneme_capabilities`).
    #[arg(long)]
    tool: Option<String>,
    /// JSON object of arguments for `--tool` (defaults to `{}`).
    #[arg(long, requires = "tool")]
    arguments: Option<String>,
    /// Complete JSON-RPC 2.0 request object (mutually exclusive with `--tool`).
    #[arg(long)]
    request: Option<String>,
}

/// Options for `daemon serve`.
#[derive(clap::Args)]
pub(crate) struct ServeArgs {
    /// Operator-authored session document: principal, workspace and scope grant.
    #[arg(long)]
    session: std::path::PathBuf,
    /// Unix socket path; defaults to `$XDG_RUNTIME_DIR/mneme/mnemed.sock`.
    #[arg(long)]
    socket: Option<std::path::PathBuf>,
    /// Loopback address for the Streamable HTTP MCP endpoint (`127.0.0.1:<port>`).
    #[arg(long)]
    http: Option<std::net::SocketAddr>,
    /// Bearer token file for HTTP; a fresh `0600` token file is written when absent.
    #[arg(long, requires = "http")]
    token_file: Option<std::path::PathBuf>,
    /// Scope the HTTP endpoint may serve; repeatable and required with `--http`.
    #[arg(long = "http-scope", requires = "http")]
    http_scopes: Vec<String>,
    /// Enable the Iroh QUIC Streamable HTTP MCP endpoint (`/mneme/mcp-http/1`).
    #[arg(long)]
    iroh: bool,
    /// Scope the Iroh QUIC endpoint may serve; repeatable and required with `--iroh`.
    #[arg(long = "iroh-scope", requires = "iroh")]
    iroh_scopes: Vec<String>,
    /// Sync state directory holding `identity.key`, `peers.json`, and `revocations.json`.
    #[arg(long, requires = "iroh")]
    iroh_state_dir: Option<std::path::PathBuf>,
    /// Local UDP bind address(es) for the Iroh QUIC endpoint (repeatable).
    #[arg(long = "iroh-bind", requires = "iroh")]
    iroh_bind: Vec<std::net::SocketAddr>,
    /// Relay mode for the Iroh QUIC endpoint (`disabled`, `private-only`, `default`).
    #[arg(long = "iroh-relay-mode", requires = "iroh", value_enum, default_value_t = iroh::policy::RelayModeArg::Disabled)]
    iroh_relay_mode: iroh::policy::RelayModeArg,
    /// Allowlisted private relay URL(s) when `--iroh-relay-mode private-only` is set.
    #[arg(long = "iroh-relay-url", requires = "iroh")]
    iroh_relay_urls: Vec<String>,
    /// Additional trusted root capability issuer `EndpointId`s (repeatable).
    #[arg(long = "iroh-trusted-root", requires = "iroh")]
    iroh_trusted_roots: Vec<String>,
    /// Per-stream I/O timeout in milliseconds for Iroh QUIC streams (defaults to 15000).
    #[arg(long, requires = "iroh")]
    iroh_io_timeout_ms: Option<u64>,
    /// Trusted Ed25519 root issuer `EndpointId` for attenuated `concap` capability tokens.
    #[arg(long = "capability-root")]
    capability_roots: Vec<String>,
    /// Vault identifier bound into capability token verification (defaults to `default`).
    #[arg(long)]
    capability_vault: Option<String>,
    /// Live-reloaded `mneme.sync-revocations.v1` revocation set JSON file.
    #[arg(long)]
    revocations: Option<std::path::PathBuf>,
    /// Require a valid attenuated capability token on every MCP and event request.
    #[arg(long)]
    require_capability: bool,
    /// Opt-in path to append content-free JSONL MCP operation trace records (or set MNEME_MCP_TRACE_PATH).
    #[arg(long)]
    trace_log: Option<std::path::PathBuf>,
    /// Harness label recorded on opt-in trace entries (or set MNEME_MCP_HARNESS).
    #[arg(long)]
    trace_harness: Option<String>,
    /// Always BLAKE3-hash every scope label in trace records (or set MNEME_MCP_TRACE_REDACT_SCOPES=1).
    #[arg(long)]
    trace_redact_scopes: bool,
}

/// Options for `daemon status`.
#[derive(clap::Args)]
pub(crate) struct StatusArgs {
    /// Unix socket path; defaults to `$XDG_RUNTIME_DIR/mneme/mnemed.sock`.
    #[arg(long)]
    socket: Option<std::path::PathBuf>,
}

/// Options for `daemon proxy`.
#[derive(clap::Args)]
pub(crate) struct ProxyArgs {
    /// Unix socket path; defaults to `$XDG_RUNTIME_DIR/mneme/mnemed.sock`.
    #[arg(long)]
    socket: Option<std::path::PathBuf>,
    /// The one scope this proxy session is bound to.
    #[arg(long)]
    scope: String,
    /// Serve in-process when no daemon is listening (requires `--session`).
    #[arg(long, requires = "session")]
    fallback_embedded: bool,
    /// Session document for the embedded fallback.
    #[arg(long)]
    session: Option<std::path::PathBuf>,
}

/// A daemon failure reported to the operator.
#[derive(Debug)]
pub(crate) struct DaemonError(String);

impl DaemonError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Reads one process environment variable.
type Environment = fn(&'static str) -> Option<std::ffi::OsString>;

/// Fills a buffer with fresh random bytes.
type Entropy = fn(&mut [u8]) -> Result<(), getrandom::Error>;

/// Reads the current UTC timestamp for capability expiry and context compilation.
type Now = fn() -> mneme_core::Timestamp;

/// The process state the daemon reads, captured once by [`run`] and passed
/// to the code that needs it.
#[derive(Clone, Copy)]
struct Ambient {
    environment: Environment,
    entropy: Entropy,
    now: Now,
}

fn system_now() -> mneme_core::Timestamp {
    mneme_store::Clock::now(&mneme_store::SystemClock)
}

/// Execute one daemon subcommand.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, DaemonError> {
    let ambient = Ambient {
        environment: std::env::var_os,
        entropy: getrandom::fill,
        now: system_now,
    };
    match command {
        Command::Serve(args) => server::serve(&args, ambient),
        Command::Status(args) => proxy::status(&args, ambient.environment),
        Command::Proxy(args) => proxy::run(&args, ambient),
        Command::Iroh { command } => iroh::run_cli(&command),
    }
}

/// The explicit socket, or the per-user runtime default `environment` names.
fn socket_path(
    explicit: Option<&std::path::Path>,
    environment: Environment,
) -> Result<std::path::PathBuf, DaemonError> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    let runtime = environment("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| DaemonError::new("--socket is required when XDG_RUNTIME_DIR is unset"))?;
    Ok(std::path::PathBuf::from(runtime)
        .join("mneme")
        .join("mnemed.sock"))
}

/// Parse one `class:local` scope label.
fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, DaemonError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| DaemonError::new("scope must be class:local"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| DaemonError::new(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local).map_err(DaemonError::new)
}
