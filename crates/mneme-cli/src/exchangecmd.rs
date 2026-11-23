//! CLI arguments for the shared signed folder and Aspen Unix-socket transports.

mod aspen;

use super::*;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Export this workspace's authored records to its device directory.
    Export {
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
    },
    /// Import every trusted peer bundle, applying deletion barriers first.
    Import {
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
    },
    /// Trust one peer's public key; this never accepts a key from a bundle.
    Trust {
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
    },
    /// Export signed bundles and asset chunks and push them over an Aspen node Unix socket.
    AspenPush {
        root: std::path::PathBuf,
        #[arg(long)]
        socket: std::path::PathBuf,
        #[arg(long)]
        device: String,
        #[arg(long = "scope", required = true)]
        scopes: Vec<String>,
        #[arg(long = "authority-ref")]
        authority_refs: Vec<String>,
    },
    /// Pull peer signed bundles and asset chunks from an Aspen node Unix socket and import them.
    AspenPull {
        root: std::path::PathBuf,
        #[arg(long)]
        socket: std::path::PathBuf,
        #[arg(long)]
        device: String,
        #[arg(long, default_value = "local-operator")]
        actor: String,
        #[arg(long = "authority-ref")]
        authority_refs: Vec<String>,
    },
    /// Run a bounded local Aspen exchange Unix-socket relay backed by a directory store.
    AspenServe {
        #[arg(long)]
        socket: std::path::PathBuf,
        #[arg(long)]
        store: std::path::PathBuf,
        /// Stop after serving this many requests (omitted = run until interrupted).
        #[arg(long)]
        max_requests: Option<usize>,
    },
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    let error =
        |error: mneme_desktop::notes::exchange::Error| crate::CliError::Message(error.to_string());
    let config = mneme_desktop::notes::exchange::configuration_directory().map_err(error)?;
    let parse = |texts: &[String]| -> Result<std::collections::BTreeSet<mneme_core::ScopeId>, crate::CliError> {
        texts.iter().map(|text| crate::parse_scope_id(text)).collect()
    };
    let report = match command {
        Command::Export {
            root,
            folder,
            device,
            scopes,
        } => mneme_desktop::notes::exchange::export(
            &config,
            &root,
            &folder,
            &device,
            &parse(&scopes)?,
        ),
        Command::Import {
            root,
            folder,
            device,
            actor,
        } => mneme_desktop::notes::exchange::import(&config, &root, &folder, &device, &actor),
        Command::Trust {
            issuer,
            public_key,
            scopes,
        } => mneme_desktop::notes::exchange::trust(&config, &issuer, &public_key, parse(&scopes)?),
        Command::AspenPush {
            root,
            socket,
            device,
            scopes,
            authority_refs,
        } => {
            let parsed_scopes = parse(&scopes)?;
            let out = aspen::push(
                &config,
                &root,
                &socket,
                &device,
                &parsed_scopes,
                &authority_refs,
            )?;
            crate::print_json(&out)?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        Command::AspenPull {
            root,
            socket,
            device,
            actor,
            authority_refs,
        } => {
            let out = aspen::pull(&config, &root, &socket, &device, &actor, &authority_refs)?;
            crate::print_json(&out)?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        Command::AspenServe {
            socket,
            store,
            max_requests,
        } => {
            let out = aspen::serve(&socket, &store, max_requests)?;
            crate::print_json(&out)?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
    }
    .map_err(error)?;
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}
