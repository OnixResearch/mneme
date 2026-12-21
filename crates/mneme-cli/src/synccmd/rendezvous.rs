//! Self-hosted private topic rendezvous server subcommand (`mneme sync rendezvous`).
//!
//! Hosts [`mneme_sync::RendezvousServer`] over `/mneme/rendezvous/1` with
//! mandatory authentication (`--topic-key-file` and/or `--allowlist`), zero
//! ambient mDNS/DHT/n0-DNS lookups, and clean shutdown on Ctrl-C, SIGTERM, or
//! `--max-seconds`. Secret topic keys are never echoed to stdout or stderr.

/// Maximum number of `--topic-key-file` flags accepted by one rendezvous server.
const MAX_TOPIC_KEY_FILES: usize = 256;
/// Maximum number of `--bind` socket addresses accepted by one rendezvous server.
const MAX_BIND_ADDRS: usize = 16;

/// `Drop`-zeroizing guard holding loaded 32-byte topic keys until ownership
/// transfers into [`mneme_sync::RendezvousServerConfig`].
struct ZeroizingTopicKeys(Vec<[u8; super::discovery::SECRET_KEY_BYTES]>);

impl ZeroizingTopicKeys {
    fn with_capacity(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    fn push(&mut self, key: [u8; super::discovery::SECRET_KEY_BYTES]) {
        self.0.push(key);
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn take(mut self) -> Vec<[u8; super::discovery::SECRET_KEY_BYTES]> {
        std::mem::take(&mut self.0)
    }
}

impl Drop for ZeroizingTopicKeys {
    fn drop(&mut self) {
        for key in &mut self.0 {
            super::discovery::wipe_key(key);
        }
    }
}

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Path(s) to 32-byte (raw or 64-hex) permitted topic secret key file(s) (repeatable).
    #[arg(long = "topic-key-file", value_name = "KEY_PATH")]
    topic_key_files: Vec<std::path::PathBuf>,
    /// Path to an explicit Mneme peer allowlist JSON restricting who may announce or query.
    #[arg(long = "allowlist", value_name = "FILE")]
    allowlist: Option<std::path::PathBuf>,
    /// Optional 64-hex Ed25519 secret key file for a persistent server EndpointId.
    #[arg(
        long = "identity",
        visible_alias = "iroh-identity",
        value_name = "KEY_PATH"
    )]
    identity: Option<std::path::PathBuf>,
    /// Optional UDP socket address(es) to bind (e.g. `127.0.0.1:0` or `0.0.0.0:9443`).
    #[arg(long = "bind", value_name = "ADDR")]
    bind_addrs: Vec<std::net::SocketAddr>,
    /// Disable Iroh relays (default for self-hosted rendezvous servers).
    #[arg(
        long = "no-relay",
        visible_alias = "iroh-no-relay",
        conflicts_with = "relay_mode"
    )]
    no_relay: bool,
    #[command(flatten)]
    relay: super::relay::Options,
    /// Maximum accepted announcement TTL in seconds.
    #[arg(long = "max-ttl-secs", value_name = "SECS")]
    max_ttl_secs: Option<u64>,
    /// Maximum tolerated clock skew in seconds.
    #[arg(long = "max-clock-skew-secs", value_name = "SECS")]
    max_clock_skew_secs: Option<u64>,
    /// Maximum peers returned in a single rendezvous response.
    #[arg(long = "max-peers-per-response", value_name = "COUNT")]
    max_peers_per_response: Option<u64>,
    /// Optional bounded run duration in seconds (omitted = wait for Ctrl-C / SIGTERM).
    #[arg(long = "max-seconds", value_name = "SECS")]
    max_seconds: Option<u64>,
    /// Optional path where readiness JSON is written atomically once bound.
    #[arg(long = "ready-file", value_name = "FILE")]
    ready_file: Option<std::path::PathBuf>,
}

struct PreparedServer {
    config: mneme_sync::RendezvousServerConfig,
    topic_tags: Vec<String>,
    allowlist_count: u64,
    relay_mode: &'static str,
    max_seconds: Option<u64>,
    ready_file: Option<std::path::PathBuf>,
}

pub(crate) fn run(args: Args) -> Result<std::process::ExitCode, crate::CliError> {
    let rt = super::runtime()?;
    let prepared = prepare_server(args, &rt)?;
    rt.block_on(serve_until_stopped(prepared))??;
    Ok(std::process::ExitCode::SUCCESS)
}

fn prepare_server(args: Args, rt: &super::SyncRuntime) -> Result<PreparedServer, crate::CliError> {
    if args.topic_key_files.len() > MAX_TOPIC_KEY_FILES {
        return Err(crate::CliError::Message(format!(
            "at most {MAX_TOPIC_KEY_FILES} --topic-key-file values"
        )));
    }
    if args.bind_addrs.len() > MAX_BIND_ADDRS {
        return Err(crate::CliError::Message(format!(
            "at most {MAX_BIND_ADDRS} --bind values"
        )));
    }
    if args.topic_key_files.is_empty() && args.allowlist.is_none() {
        return Err(crate::CliError::Message(
            "rendezvous server requires at least one --topic-key-file or an explicit --allowlist"
                .to_owned(),
        ));
    }
    let (topic_keys, topic_tags) = load_topic_keys(&args.topic_key_files)?;
    let (allowlist, allowlist_count) = load_optional_allowlist(args.allowlist.as_deref())?;
    let (relay_mode, relay_preference) = if args.no_relay {
        ("disabled", mneme_sync::RelayPreference::Disabled)
    } else {
        resolve_server_relay(rt, &args.relay)?
    };
    let secret_key = load_server_identity(args.identity.as_deref())?;

    let mut config =
        mneme_sync::RendezvousServerConfig::new(secret_key, super::sync_clock(), args.bind_addrs)
            .with_relay(relay_preference);
    if !topic_keys.is_empty() {
        config = config
            .with_allowed_topic_keys(topic_keys.take())
            .map_err(super::sync_error)?;
    }
    if let Some(shared) = allowlist {
        config = config.with_allowlist(shared);
    }
    if let Some(max_ttl_secs) = args.max_ttl_secs {
        config = config
            .with_max_ttl_secs(max_ttl_secs)
            .map_err(super::sync_error)?;
    }
    if let Some(max_clock_skew_secs) = args.max_clock_skew_secs {
        config = config
            .with_max_clock_skew_secs(max_clock_skew_secs)
            .map_err(super::sync_error)?;
    }
    if let Some(max_peers_per_response) = args.max_peers_per_response {
        config = config
            .with_max_peers_per_response(max_peers_per_response)
            .map_err(super::sync_error)?;
    }
    config.validate().map_err(super::sync_error)?;
    Ok(PreparedServer {
        config,
        topic_tags,
        allowlist_count,
        relay_mode,
        max_seconds: args.max_seconds,
        ready_file: args.ready_file,
    })
}

fn load_topic_keys(
    paths: &[std::path::PathBuf],
) -> Result<(ZeroizingTopicKeys, Vec<String>), crate::CliError> {
    let mut keys = ZeroizingTopicKeys::with_capacity(paths.len());
    let mut tags = Vec::with_capacity(paths.len());
    for path in paths {
        let key = super::discovery::load_secret_key_32("topic key", path)
            .map_err(crate::CliError::Message)?;
        tags.push(super::discovery::topic_tag_prefix(&key));
        keys.push(key);
    }
    Ok((keys, tags))
}

fn load_optional_allowlist(
    path: Option<&std::path::Path>,
) -> Result<(Option<mneme_sync::SharedAllowlist>, u64), crate::CliError> {
    let Some(path) = path else {
        return Ok((None, 0));
    };
    verify_regular_file("allowlist", path)?;
    let list = mneme_sync::PeerAllowlist::load(path).map_err(super::sync_error)?;
    let count = list.len_u64();
    Ok((Some(mneme_sync::SharedAllowlist::new(list)), count))
}

fn verify_regular_file(label: &str, path: &std::path::Path) -> Result<(), crate::CliError> {
    let failure = |detail: &dyn std::fmt::Display| {
        crate::CliError::Message(format!("read {label} {}: {detail}", path.display()))
    };
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| failure(&error))?;
    let file = std::fs::File::from(fd);
    let metadata = file.metadata().map_err(|error| failure(&error))?;
    if !metadata.file_type().is_file() {
        return Err(failure(&"not a regular file"));
    }
    Ok(())
}

fn resolve_server_relay(
    rt: &super::SyncRuntime,
    options: &super::relay::Options,
) -> Result<(&'static str, mneme_sync::RelayPreference), crate::CliError> {
    let preference =
        super::relay::Preference::from_args(options).map_err(crate::CliError::Message)?;
    let Some(preference) = preference else {
        return Ok(("disabled", mneme_sync::RelayPreference::Disabled));
    };
    let probes = rt.block_on(super::relay::probe_relays(
        preference.relay_urls(),
        super::RELAY_PROBE_TIMEOUT,
        getrandom::fill,
    ))?;
    let selection = preference
        .select(&probes)
        .map_err(crate::CliError::Message)?;
    if selection.status == super::relay::SelectionStatus::FailClosedBlocked {
        super::report_sync_warning(
            Err::<(), _>(
                "no private relay passed the relay probes; rendezvous server relays are disabled",
            ),
            "relay",
        )?;
    }
    Ok((preference.name(), selection.engine))
}

fn load_server_identity(
    path: Option<&std::path::Path>,
) -> Result<iroh::SecretKey, crate::CliError> {
    match path {
        Some(path) => mneme_sync::load_or_create_secret_key(path).map_err(super::sync_error),
        None => mneme_sync::generate_secret_key().map_err(super::sync_error),
    }
}

async fn serve_until_stopped(prepared: PreparedServer) -> Result<(), crate::CliError> {
    let PreparedServer {
        config,
        topic_tags,
        allowlist_count,
        relay_mode,
        max_seconds,
        ready_file,
    } = prepared;
    let has_allowlist = config.allowlist.is_some();
    let allowed_topics_count = config.allowed_topic_keys.len();
    let max_ttl_secs = config.max_ttl_secs;
    let max_clock_skew_secs = config.max_clock_skew_secs;
    let max_peers_per_response = config.max_peers_per_response;

    let server = mneme_sync::RendezvousServer::bind(config)
        .await
        .map_err(super::sync_error)?;
    let addr = server.addr();
    let addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();
    let relay_urls: Vec<String> = addr.relay_urls().map(ToString::to_string).collect();
    let ready = serde_json::json!({
        "nodeId": server.node_id().to_string(),
        "addrs": addrs,
        "relayUrls": relay_urls,
        "allowedTopicsCount": allowed_topics_count,
        "topicTags": topic_tags,
        "hasAllowlist": has_allowlist,
        "allowlistCount": allowlist_count,
        "relayMode": relay_mode,
        "maxTtlSecs": max_ttl_secs,
        "maxClockSkewSecs": max_clock_skew_secs,
        "maxPeersPerResponse": max_peers_per_response,
    });
    if let Some(path) = ready_file.as_deref() {
        super::write_ready_file(path, &ready, getrandom::fill)?;
    }
    crate::write_stdout(&format!("{ready}\n"))?;
    super::wait_for_stop(max_seconds).await?;
    server.shutdown().await.map_err(super::sync_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn prepare_server_refuses_more_than_max_bind_addrs() -> TestResult {
        let rt = super::super::runtime().map_err(|error| error.to_string())?;
        let bind_addrs =
            vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0)); MAX_BIND_ADDRS.saturating_add(1)];
        let args = Args {
            topic_key_files: Vec::new(),
            allowlist: None,
            identity: None,
            bind_addrs,
            no_relay: true,
            relay: super::super::relay::Options::default(),
            max_ttl_secs: None,
            max_clock_skew_secs: None,
            max_peers_per_response: None,
            max_seconds: None,
            ready_file: None,
        };
        let error = match prepare_server(args, &rt) {
            Ok(_) => return Err("excess --bind values must fail closed".into()),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("at most 16 --bind values"), "{error}");
        Ok(())
    }

    #[test]
    fn zeroizing_topic_keys_transfers_and_empties_guard_on_take() {
        let key = [0x5a_u8; super::super::discovery::SECRET_KEY_BYTES];
        let mut guard = ZeroizingTopicKeys::with_capacity(1);
        assert!(guard.is_empty());
        guard.push(key);
        assert!(!guard.is_empty());
        let taken = guard.take();
        assert_eq!(taken, vec![key]);
    }
}
