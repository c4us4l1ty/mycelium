use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use ed25519_dalek::SigningKey;
use fs2::FileExt;
use mycelium_core::{
    advance_trust_state, artifact_sha256, next_release_version_state, sign_key_transition,
    sign_release, verify_artifact, verify_artifact_commitment, verify_key_transition,
    verify_pinned_release, verify_release, verify_trust_state_release, AppIdentity,
    ArtifactDescriptor, CapabilityRequest, PublisherPublicKey, PublisherTrustPin,
    PublisherTrustState, ReleasePayload, ReleaseVersionState, SignedKeyTransition, HOST_ABI,
    RELEASE_FORMAT, TRUST_PIN_FORMAT,
};
use mycelium_trust_store::{NativeCatalogEntry, OsNativeCatalog, OsTrustStore};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use tempfile::TempDir;
use url::Url;
use wasmparser::{
    CompositeInnerType, ExternalKind, Parser as WasmParser, Payload, TypeRef, ValType, Validator,
};

const MAX_PROJECT_CONFIG_BYTES: usize = 1024 * 1024;
const MAX_RELEASE_DESCRIPTOR_BYTES: usize = 1024 * 1024;
const MAX_DISCOVERY_INDEX_BYTES: usize = 1024 * 1024;
const MAX_DISCOVERY_ENTRIES: usize = 1000;
const MAX_PUBLISHER_KEY_RECORD_BYTES: usize = 16 * 1024;
const MAX_TRUST_PIN_BYTES: usize = 16 * 1024;
const MAX_TRUST_STATE_BYTES: usize = 16 * 1024;
const MAX_RELEASE_VERSION_STATE_BYTES: usize = 16 * 1024;
const MAX_KEY_TRANSITION_BYTES: usize = 64 * 1024;
const MAX_PRIVATE_KEY_BYTES: usize = 32;
const MAX_WASM_ARTIFACT_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "mycelium",
    version,
    about = "Build and verify Mycelium releases from existing app projects"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Add a Mycelium project descriptor to an existing source repository.
    Init(InitArgs),
    /// Generate publisher signing keys; private material stays local.
    Keygen(KeygenArgs),
    /// Run the configured project build and produce a signed release directory.
    Build(BuildArgs),
    /// Copy a verified release atomically to a local web root or mounted publisher directory.
    Publish(PublishArgs),
    /// Launch a local release or fetch a direct HTTPS origin through the experimental native host.
    Run(RunArgs),
    /// Verify a signature, supplied publisher key, optional pin, and artifact.
    /// Trust in the key or pin source must be established separately; optional release state checks SemVer rollback.
    Verify(VerifyArgs),
    /// Create a non-overwriting app/key pin after independent fingerprint confirmation.
    Pin(PinArgs),
    /// Print a publisher-key fingerprint for comparison through an independent channel.
    Fingerprint(FingerprintArgs),
    /// Sign a successor-key authorization with the current publisher key.
    Transition(TransitionArgs),
    /// Verify a transition against explicit current trust state and candidate keys.
    VerifyTransition(VerifyTransitionArgs),
    /// Initialize sequence state from an independently trusted publisher pin.
    TrustStateInit(TrustStateInitArgs),
    /// Advance to a new, non-overwriting trust-state file after verifying a transition.
    TrustStateAdvance(TrustStateAdvanceArgs),
    /// Initialize app trust state in the operating-system credential store from a trusted pin.
    TrustStoreInit(TrustStoreInitArgs),
    /// Apply the next authorized key transition to the operating-system credential store.
    TrustStoreAdvance(TrustStoreAdvanceArgs),
    /// Search an optional public HTTPS index; index data is never treated as publisher trust.
    Discover(DiscoverArgs),
    /// Manage user-selected native launcher entries in the OS credential store.
    Catalog(CatalogArgs),
}

#[derive(Debug, Args)]
struct InitArgs {
    #[arg(long)]
    id: Option<String>,
    #[arg(long)]
    name: Option<String>,
    #[arg(long, default_value = "build/mycelium.wasm")]
    artifact: String,
    #[arg(long, default_value = "mycelium.json")]
    config: PathBuf,
}

#[derive(Debug, Args)]
struct KeygenArgs {
    #[arg(long, default_value = ".mycelium/publisher")]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct BuildArgs {
    #[arg(long, default_value = "mycelium.json")]
    config: PathBuf,
    #[arg(long, default_value = "dist/mycelium")]
    out: PathBuf,
    #[arg(long)]
    key: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct PublishArgs {
    /// Existing release directory produced by `mycelium build`.
    #[arg(long, default_value = "dist/mycelium")]
    release_dir: PathBuf,
    /// New destination directory on a local web root or mounted publisher storage. Must not exist.
    #[arg(long)]
    destination: PathBuf,
    /// Optional public HTTPS directory URL corresponding to the destination; informational only.
    #[arg(long)]
    origin: Option<String>,
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Existing local signed release descriptor.
    #[arg(long, conflicts_with = "origin", required_unless_present = "origin")]
    release: Option<PathBuf>,
    /// HTTPS directory URL containing release.json, publisher.public.json, and the artifact.
    #[arg(long, conflicts_with = "release", required_unless_present = "release")]
    origin: Option<String>,
    /// Optional publisher public-key record; remote mode fetches this from the origin if omitted.
    #[arg(long, visible_alias = "publisher-key")]
    key: Option<PathBuf>,
    /// Explicit path to the experimental native host executable.
    #[arg(long)]
    host_binary: PathBuf,
    /// Independently verified app/key pin.
    #[arg(long, conflicts_with_all = ["state", "os_trust_store"])]
    pin: Option<PathBuf>,
    /// Caller-maintained trust-state file (not protected against local tampering or rollback).
    #[arg(long, conflicts_with_all = ["pin", "os_trust_store"])]
    state: Option<PathBuf>,
    /// Use trust state stored in the OS credential service.
    #[arg(long, conflicts_with_all = ["pin", "state"])]
    os_trust_store: bool,
    /// Optional caller-maintained SemVer rollback floor (local file can be rolled back).
    #[arg(long)]
    release_state: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct VerifyArgs {
    #[arg(long)]
    release: PathBuf,
    #[arg(long)]
    key: PathBuf,
    /// Optional app/key binding from an independently trusted host pin file.
    #[arg(long, conflicts_with = "state")]
    pin: Option<PathBuf>,
    /// Optional active app/key binding and transition state from a protected trust store.
    #[arg(long, conflicts_with = "pin")]
    state: Option<PathBuf>,
    /// Optional caller-maintained SemVer release-version floor.
    #[arg(long)]
    release_state: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct PinArgs {
    #[arg(long)]
    app_id: String,
    #[arg(long)]
    key: PathBuf,
    /// Fingerprint compared out-of-band; it must not be copied from the untrusted release.
    #[arg(long)]
    confirm_key_id: String,
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct FingerprintArgs {
    #[arg(long)]
    key: PathBuf,
}

#[derive(Debug, Args)]
struct TransitionArgs {
    #[arg(long)]
    app_id: String,
    #[arg(long)]
    sequence: u64,
    #[arg(long)]
    from_key: PathBuf,
    #[arg(long)]
    to_key: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct VerifyTransitionArgs {
    #[arg(long)]
    transition: PathBuf,
    #[arg(long)]
    app_id: String,
    /// The next sequence value held by the verifier's independent trust state.
    #[arg(long)]
    expected_sequence: u64,
    #[arg(long)]
    previous_key: PathBuf,
    #[arg(long)]
    next_key: PathBuf,
}

#[derive(Debug, Args)]
struct TrustStateInitArgs {
    #[arg(long)]
    pin: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct TrustStateAdvanceArgs {
    #[arg(long)]
    state: PathBuf,
    #[arg(long)]
    transition: PathBuf,
    #[arg(long)]
    previous_key: PathBuf,
    #[arg(long)]
    next_key: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct TrustStoreInitArgs {
    /// Pin whose publisher fingerprint was verified through an independent channel.
    #[arg(long)]
    pin: PathBuf,
}

#[derive(Debug, Args)]
struct TrustStoreAdvanceArgs {
    #[arg(long)]
    transition: PathBuf,
    #[arg(long)]
    previous_key: PathBuf,
    #[arg(long)]
    next_key: PathBuf,
}

#[derive(Debug, Args)]
struct DiscoverArgs {
    /// HTTPS URL of an optional JSON index; entries only locate publisher origins.
    #[arg(long)]
    index: String,
    /// Filter by app ID or signed app name, case-insensitively.
    #[arg(long)]
    query: Option<String>,
    /// Maximum number of records to verify from this selected index.
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicDiscoveryIndex {
    format: String,
    entries: Vec<PublicDiscoveryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicDiscoveryEntry {
    app_id: String,
    name: String,
    origin: String,
}

#[derive(Debug, Args)]
struct CatalogArgs {
    #[command(subcommand)]
    command: CatalogCommands,
}

#[derive(Debug, Subcommand)]
enum CatalogCommands {
    /// Add a launcher shortcut after OS-backed publisher trust has been initialized.
    Add(CatalogAddArgs),
    /// List user-selected entries; this does not fetch or update app releases.
    List,
    /// Remove a launcher shortcut without deleting the separately protected publisher trust state.
    Remove(CatalogRemoveArgs),
    /// Fetch and launch a selected app from its saved publisher HTTPS origin.
    Launch(CatalogLaunchArgs),
}

#[derive(Debug, Args)]
struct CatalogAddArgs {
    #[arg(long)]
    app_id: String,
    #[arg(long)]
    name: String,
    /// HTTPS release directory (not a trust anchor).
    #[arg(long)]
    origin: String,
}

#[derive(Debug, Args)]
struct CatalogRemoveArgs {
    #[arg(long)]
    app_id: String,
}

#[derive(Debug, Args)]
struct CatalogLaunchArgs {
    #[arg(long)]
    app_id: String,
    #[arg(long)]
    host_binary: PathBuf,
    /// Optional local SemVer rollback floor; this file is not protected from rollback.
    #[arg(long)]
    release_state: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectConfig {
    format: String,
    app: AppIdentity,
    abi: String,
    target: String,
    build: BuildSpec,
    artifact: String,
    publisher_key: String,
    capabilities: Vec<CapabilityRequest>,
    #[serde(default)]
    release_origins: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildSpec {
    command: Option<String>,
    args: Vec<String>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::Init(args) => init(args),
        Commands::Keygen(args) => keygen(args),
        Commands::Build(args) => build(args),
        Commands::Publish(args) => publish(args),
        Commands::Run(args) => run(args),
        Commands::Verify(args) => verify(args),
        Commands::Pin(args) => pin(args),
        Commands::Fingerprint(args) => fingerprint(args),
        Commands::Transition(args) => transition(args),
        Commands::VerifyTransition(args) => verify_transition(args),
        Commands::TrustStateInit(args) => trust_state_init(args),
        Commands::TrustStateAdvance(args) => trust_state_advance(args),
        Commands::TrustStoreInit(args) => trust_store_init(args),
        Commands::TrustStoreAdvance(args) => trust_store_advance(args),
        Commands::Discover(args) => discover(args),
        Commands::Catalog(args) => catalog(args),
    }
}

fn init(args: InitArgs) -> Result<()> {
    let root = std::env::current_dir()?;
    let folder = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("app");
    let slug = slugify(folder);
    let id = args.id.unwrap_or_else(|| format!("publisher.{slug}"));
    let name = args.name.unwrap_or_else(|| folder.to_string());
    let config = ProjectConfig {
        format: "mycelium.project.v0".into(),
        app: AppIdentity {
            id,
            name,
            version: "0.1.0".into(),
        },
        abi: HOST_ABI.into(),
        target: "wasm32-unknown-unknown".into(),
        build: BuildSpec {
            command: None,
            args: vec![],
        },
        artifact: args.artifact,
        publisher_key: ".mycelium/publisher.key".into(),
        capabilities: vec![],
        release_origins: vec![],
    };
    let path = root.join(args.config);
    if path.exists() {
        bail!(
            "{} already exists; refusing to overwrite it",
            path.display()
        );
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(&config)?;
    bytes.push(b'\n');
    write_new_file(&path, &bytes, 0o644)?;
    println!(
        "Created {}. No application source was generated or changed.",
        path.display()
    );
    println!("Configure build.command/build.args and artifact for your existing project, then run `mycelium keygen`.");
    Ok(())
}

fn keygen(args: KeygenArgs) -> Result<()> {
    let private_path = args.out.with_extension("key");
    let public_path = args.out.with_extension("public.json");
    if path_entry_exists(&private_path) || path_entry_exists(&public_path) {
        bail!("refusing to overwrite existing publisher key files");
    }
    if let Some(parent) = private_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let signing_key = SigningKey::generate(&mut OsRng);
    let public_key = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
    let mut public_bytes = serde_json::to_vec_pretty(&public_key)?;
    public_bytes.push(b'\n');
    write_new_file(&private_path, &signing_key.to_bytes(), 0o600)?;
    if let Err(error) = write_new_file(&public_path, &public_bytes, 0o644) {
        let _ = fs::remove_file(&private_path);
        return Err(error).context("writing publisher public-key record");
    }

    println!("Created Ed25519 publisher key {}", public_key.key_id);
    println!("Private key: {} (keep secret)", private_path.display());
    println!(
        "Public key:  {} (pin through an independent trust mechanism)",
        public_path.display()
    );
    Ok(())
}

fn build(args: BuildArgs) -> Result<()> {
    let root = std::env::current_dir()?;
    let config_path = root.join(&args.config);
    let config: ProjectConfig =
        serde_json::from_slice(&read_bounded(&config_path, MAX_PROJECT_CONFIG_BYTES)?)?;
    validate_project_config(&config)?;
    if let Some(command) = &config.build.command {
        let status = Command::new(command)
            .args(&config.build.args)
            .current_dir(&root)
            .status()
            .with_context(|| format!("starting configured build command `{command}`"))?;
        if !status.success() {
            bail!("configured project build failed with {status}");
        }
    }

    let source = project_path(&root, Path::new(&config.artifact))?;
    let wasm = read_bounded(&source, MAX_WASM_ARTIFACT_BYTES)
        .with_context(|| format!("reading app artifact {}", source.display()))?;
    validate_guest_module(&wasm)?;
    let key_path = args.key.unwrap_or_else(|| root.join(&config.publisher_key));
    let signing_key = read_signing_key(&key_path)?;

    let payload = ReleasePayload {
        format: RELEASE_FORMAT.into(),
        app: config.app,
        abi: config.abi,
        target: config.target,
        artifact: ArtifactDescriptor {
            path: "app.wasm".into(),
            media_type: "application/wasm".into(),
            size: wasm.len() as u64,
            sha256: artifact_sha256(&wasm),
        },
        capabilities: config.capabilities,
        origins: (!config.release_origins.is_empty()).then_some(config.release_origins),
    };
    let (release, public_key) = sign_release(payload, &signing_key)?;
    let output = if args.out.is_absolute() {
        args.out
    } else {
        root.join(args.out)
    };
    let output = publish_release_directory(&output, &wasm, &release, &public_key)?;
    println!(
        "Built {}@{}",
        release.payload.app.id, release.payload.app.version
    );
    println!("Release digest: {}", release.release_hash);
    println!("Output directory: {}", output.display());
    println!(
        "Publish this directory at a developer-controlled origin; the host loads it when launched."
    );
    Ok(())
}

fn publish(args: PublishArgs) -> Result<()> {
    let origin = args.origin.as_deref().map(parse_https_origin).transpose()?;
    let source = if args.release_dir.is_absolute() {
        args.release_dir
    } else {
        std::env::current_dir()?.join(args.release_dir)
    };
    let release: mycelium_core::SignedRelease = serde_json::from_slice(
        &read_bounded(&source.join("release.json"), MAX_RELEASE_DESCRIPTOR_BYTES)
            .context("reading release descriptor from publish directory")?,
    )?;
    let public_key: PublisherPublicKey = serde_json::from_slice(
        &read_bounded(
            &source.join("publisher.public.json"),
            MAX_PUBLISHER_KEY_RECORD_BYTES,
        )
        .context("reading publisher key from publish directory")?,
    )?;
    verify_release(&release, &public_key)
        .context("checking release signature and publisher-key self-consistency")?;
    if let Some(selected_origin) = &origin {
        ensure_release_origin_allowed(&release, selected_origin)
            .context("checking signed release origin before publication")?;
    }
    let artifact_path = source.join(&release.payload.artifact.path);
    let artifact = read_bounded(&artifact_path, MAX_WASM_ARTIFACT_BYTES)
        .with_context(|| format!("reading artifact {}", artifact_path.display()))?;
    verify_artifact(&release, &artifact).context("checking signed artifact commitment")?;

    let destination = if args.destination.is_absolute() {
        args.destination
    } else {
        std::env::current_dir()?.join(args.destination)
    };
    let published = publish_release_directory(&destination, &artifact, &release, &public_key)?;
    println!(
        "Published {}@{} to local directory {}",
        release.payload.app.id,
        release.payload.app.version,
        published.display()
    );
    println!(
        "Release digest: {}; publisher key: {}",
        release.release_hash, public_key.key_id
    );
    if let Some(origin) = origin {
        println!("Serve this directory at {}", origin);
        println!("Publication checks passed against the included key; that key's identity still requires independent trust.");
    } else {
        println!("Publication checks passed against the included key; that key's identity still requires independent trust.");
    }
    Ok(())
}

fn run(args: RunArgs) -> Result<()> {
    validate_run_trust_source(&args)?;
    let prepared = prepare_run_inputs(&args)?;
    let mut command = build_host_command(&args, &prepared.release_path, &prepared.key_path);
    let status = command
        .status()
        .with_context(|| format!("starting native host {}", args.host_binary.display()))?;
    if !status.success() {
        bail!("native host exited with {status}");
    }
    // Keep the transient remote staging directory alive until the host exits.
    drop(prepared);
    Ok(())
}

fn validate_run_trust_source(args: &RunArgs) -> Result<()> {
    let trust_sources = [
        args.pin.is_some(),
        args.state.is_some(),
        args.os_trust_store,
    ]
    .into_iter()
    .filter(|provided| *provided)
    .count();
    if trust_sources != 1 {
        bail!("provide exactly one of --pin, --state, or --os-trust-store");
    }
    Ok(())
}

struct PreparedRunInputs {
    release_path: PathBuf,
    key_path: PathBuf,
    _staging: Option<TempDir>,
}

fn prepare_run_inputs(args: &RunArgs) -> Result<PreparedRunInputs> {
    if let Some(origin) = &args.origin {
        stage_remote_release(origin, args)
    } else {
        let release_path = args
            .release
            .clone()
            .context("provide --release or --origin")?;
        let key_path = args
            .key
            .clone()
            .context("local launch requires --key/--publisher-key")?;
        Ok(PreparedRunInputs {
            release_path,
            key_path,
            _staging: None,
        })
    }
}

fn build_host_command(args: &RunArgs, release_path: &Path, key_path: &Path) -> Command {
    let mut command = Command::new(&args.host_binary);
    command
        .arg("--release")
        .arg(release_path)
        .arg("--key")
        .arg(key_path);
    if let Some(pin) = &args.pin {
        command.arg("--pin").arg(pin);
    } else if let Some(state) = &args.state {
        command.arg("--state").arg(state);
    } else {
        command.arg("--os-trust-store");
    }
    if let Some(release_state) = &args.release_state {
        command.arg("--release-state").arg(release_state);
    }
    command
}

fn stage_remote_release(origin: &str, args: &RunArgs) -> Result<PreparedRunInputs> {
    let base = parse_https_origin(origin)?;
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(30))
        .timeout_write(std::time::Duration::from_secs(10))
        .build();

    let release_url = origin_resource_url(&base, "release.json")?;
    let release_bytes = fetch_bounded(&agent, &release_url, MAX_RELEASE_DESCRIPTOR_BYTES)?;
    let release: mycelium_core::SignedRelease = serde_json::from_slice(&release_bytes)
        .context("parsing remote signed release descriptor")?;
    release.payload.validate()?;
    ensure_release_origin_allowed(&release, &base)?;

    let key_bytes = match args.key.as_deref() {
        Some(path) => read_bounded(path, MAX_PUBLISHER_KEY_RECORD_BYTES)
            .with_context(|| format!("reading publisher key {}", path.display()))?,
        None => {
            let key_url = origin_resource_url(&base, "publisher.public.json")?;
            fetch_bounded(&agent, &key_url, MAX_PUBLISHER_KEY_RECORD_BYTES)?
        }
    };
    let public_key: PublisherPublicKey =
        serde_json::from_slice(&key_bytes).context("parsing remote publisher key")?;
    verify_remote_trust(&release, &public_key, args)?;

    let artifact_url = origin_resource_url(&base, &release.payload.artifact.path)?;
    let artifact_limit = usize::try_from(release.payload.artifact.size)
        .context("remote artifact size does not fit this host")?;

    let staging = TempDir::new().context("creating transient remote-release staging directory")?;
    let release_path = staging.path().join("release.json");
    let key_path = staging.path().join("publisher.public.json");
    write_new_file(&release_path, &release_bytes, 0o600)?;
    write_new_file(&key_path, &key_bytes, 0o600)?;

    let artifact_relative = Path::new(&release.payload.artifact.path);
    let artifact_path = staging.path().join(artifact_relative);
    if !artifact_path.starts_with(staging.path()) {
        bail!("remote artifact path escapes transient staging directory");
    }
    if let Some(parent) = artifact_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let (artifact_size, artifact_digest) =
        fetch_bounded_to_file(&agent, &artifact_url, artifact_limit, &artifact_path)?;
    verify_artifact_commitment(&release, artifact_size, &artifact_digest)
        .context("verifying streamed artifact size and digest")?;

    Ok(PreparedRunInputs {
        release_path,
        key_path,
        _staging: Some(staging),
    })
}

fn verify_remote_trust(
    release: &mycelium_core::SignedRelease,
    public_key: &PublisherPublicKey,
    args: &RunArgs,
) -> Result<()> {
    if let Some(path) = &args.pin {
        let pin: PublisherTrustPin =
            serde_json::from_slice(&read_bounded(path, MAX_TRUST_PIN_BYTES)?)?;
        verify_pinned_release(release, &pin, public_key)?;
    } else if let Some(path) = &args.state {
        let state: PublisherTrustState =
            serde_json::from_slice(&read_bounded(path, MAX_TRUST_STATE_BYTES)?)?;
        verify_trust_state_release(release, &state, public_key)?;
    } else {
        let store = OsTrustStore::default();
        let state = store
            .load(&release.payload.app.id)
            .context("loading OS-backed trust state before remote artifact fetch")?
            .context("no OS-backed trust state initialized for remote app")?;
        verify_trust_state_release(release, &state, public_key)?;
    }
    Ok(())
}

fn ensure_release_origin_allowed(
    release: &mycelium_core::SignedRelease,
    selected: &Url,
) -> Result<()> {
    if let Some(allowed_origins) = &release.payload.origins {
        if !allowed_origins
            .iter()
            .any(|allowed| allowed == selected.as_str())
        {
            bail!("selected release origin is not authorized by the signed descriptor");
        }
    }
    Ok(())
}

fn parse_https_origin(origin: &str) -> Result<Url> {
    let mut base = Url::parse(origin).context("parsing HTTPS release origin")?;
    if base.scheme() != "https"
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        bail!("release origin must be a plain HTTPS directory URL without credentials, query, or fragment");
    }
    if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    Ok(base)
}

fn origin_resource_url(base: &Url, relative: &str) -> Result<Url> {
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.contains('\\')
        || relative.contains(':')
        || !relative
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte))
        || relative
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        bail!("release resource path must be safe and relative");
    }
    let mut url = base.clone();
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| anyhow::anyhow!("HTTPS origin cannot accept path segments"))?;
        segments.pop_if_empty();
        for segment in relative.split('/') {
            segments.push(segment);
        }
    }
    Ok(url)
}

fn fetch_bounded(agent: &ureq::Agent, url: &Url, limit: usize) -> Result<Vec<u8>> {
    let response = agent
        .get(url.as_str())
        .call()
        .with_context(|| format!("fetching {url}"))?;
    if response.status() != 200 {
        bail!("fetching {url} returned HTTP status {}", response.status());
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading response from {url}"))?;
    if bytes.len() > limit {
        bail!("response from {url} exceeds the {limit} byte limit");
    }
    Ok(bytes)
}

fn fetch_bounded_to_file(
    agent: &ureq::Agent,
    url: &Url,
    limit: usize,
    path: &Path,
) -> Result<(u64, String)> {
    let response = agent
        .get(url.as_str())
        .call()
        .with_context(|| format!("fetching {url}"))?;
    if response.status() != 200 {
        bail!("fetching {url} returned HTTP status {}", response.status());
    }
    if let Some(content_length) = response.header("Content-Length") {
        let declared = content_length
            .parse::<u64>()
            .context("invalid artifact Content-Length header")?;
        if declared > limit as u64 {
            bail!("artifact response declares {declared} bytes, above the {limit} byte limit");
        }
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("creating staged artifact {}", path.display()))?;
    let (size, digest) = copy_bounded_and_hash(response.into_reader(), &mut file, limit)
        .with_context(|| format!("streaming bounded artifact from {url}"))?;
    file.flush().context("flushing staged artifact")?;
    file.sync_all().context("syncing staged artifact")?;
    Ok((size, digest))
}

fn copy_bounded_and_hash<R: Read, W: Write>(
    reader: R,
    writer: &mut W,
    limit: usize,
) -> Result<(u64, String)> {
    let limit_u64 = u64::try_from(limit).context("artifact size limit does not fit u64")?;
    let mut reader = reader.take(limit_u64.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .context("streamed artifact size overflow")?;
        if total > limit_u64 {
            bail!("artifact stream exceeds the {limit} byte limit");
        }
        writer.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
    }
    Ok((total, hex::encode(hasher.finalize())))
}

fn update_release_version_state_file(
    path: &Path,
    release: &mycelium_core::SignedRelease,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).context("creating release-version-state directory")?;
    let mut lock_name = path
        .file_name()
        .context("release-version-state path must name a file")?
        .to_os_string();
    lock_name.push(".lock");
    let lock_path = parent.join(lock_name);
    let lock_file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("opening release-version-state lock {}", lock_path.display()))?;
    lock_file
        .lock_exclusive()
        .with_context(|| format!("locking release-version state {}", lock_path.display()))?;

    let current = if path.exists() {
        let bytes = read_bounded(path, MAX_RELEASE_VERSION_STATE_BYTES)?;
        Some(serde_json::from_slice::<ReleaseVersionState>(&bytes)?)
    } else {
        None
    };
    let next = next_release_version_state(release, current.as_ref())?;
    if current.as_ref() == Some(&next) {
        return Ok(());
    }
    let mut bytes = serde_json::to_vec_pretty(&next)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_RELEASE_VERSION_STATE_BYTES {
        bail!("release-version state exceeds the {MAX_RELEASE_VERSION_STATE_BYTES} byte limit");
    }
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .context("creating staged release-version-state file")?;
    staged.write_all(&bytes)?;
    staged.as_file().sync_all()?;
    staged
        .persist(path)
        .map_err(|error| error.error)
        .context("atomically replacing release-version state")?;
    Ok(())
}

fn verify(args: VerifyArgs) -> Result<()> {
    let release: mycelium_core::SignedRelease =
        serde_json::from_slice(&read_bounded(&args.release, MAX_RELEASE_DESCRIPTOR_BYTES)?)?;
    let public_key: PublisherPublicKey =
        serde_json::from_slice(&read_bounded(&args.key, MAX_PUBLISHER_KEY_RECORD_BYTES)?)?;
    let pin = args
        .pin
        .as_ref()
        .map(|path| read_bounded(path, MAX_TRUST_PIN_BYTES))
        .transpose()?
        .map(|bytes| serde_json::from_slice::<PublisherTrustPin>(&bytes))
        .transpose()?;
    let state = args
        .state
        .as_ref()
        .map(|path| read_bounded(path, MAX_TRUST_STATE_BYTES))
        .transpose()?
        .map(|bytes| serde_json::from_slice::<PublisherTrustState>(&bytes))
        .transpose()?;
    if pin.is_some() && state.is_some() {
        bail!("choose either --pin or --state, not both");
    }
    if args.release_state.is_some() && pin.is_none() && state.is_none() {
        bail!("--release-state requires an independently trusted --pin or active --state");
    }
    if let Some(state) = &state {
        verify_trust_state_release(&release, state, &public_key)?;
    } else if let Some(pin) = &pin {
        verify_pinned_release(&release, pin, &public_key)?;
    } else {
        verify_release(&release, &public_key)?;
    }
    let artifact_path = args
        .release
        .parent()
        .unwrap_or(Path::new("."))
        .join(&release.payload.artifact.path);
    let artifact = read_bounded(&artifact_path, MAX_WASM_ARTIFACT_BYTES)?;
    verify_artifact(&release, &artifact)?;
    if let Some(path) = &args.release_state {
        update_release_version_state_file(path, &release)?;
    }
    println!(
        "Verified {}@{}",
        release.payload.app.id, release.payload.app.version
    );
    println!("Release digest: {}", release.release_hash);
    if pin.is_some() {
        println!("The release matched the supplied app/key pin; trust in the pin's source remains external.");
    } else if let Some(state) = &state {
        println!(
            "The release matched active trust state at transition sequence {}.",
            state.sequence
        );
    } else {
        println!(
            "No app/key pin or trust state was supplied; publisher identity is not established by this command."
        );
    }
    if args.release_state.is_some() {
        println!("The caller-maintained SemVer release floor was checked and updated.");
    } else {
        println!("Release-version rollback policy was not checked.");
    }
    Ok(())
}

fn pin(args: PinArgs) -> Result<()> {
    let key_bytes = read_bounded(&args.key, MAX_PUBLISHER_KEY_RECORD_BYTES)?;
    let public_key: PublisherPublicKey = serde_json::from_slice(&key_bytes)?;
    let pin = create_trust_pin(&args.app_id, &public_key, &args.confirm_key_id)?;
    if path_entry_exists(&args.out) {
        bail!(
            "refusing to overwrite existing trust pin {}",
            args.out.display()
        );
    }
    if let Some(parent) = args
        .out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut pin_bytes = serde_json::to_vec_pretty(&pin)?;
    pin_bytes.push(b'\n');
    write_new_file(&args.out, &pin_bytes, 0o600).context("writing trust pin")?;
    println!("Created pin for {} with key {}", pin.app_id, pin.key_id);
    println!("Only trust this pin if you compared the fingerprint through an independent channel.");
    Ok(())
}

fn fingerprint(args: FingerprintArgs) -> Result<()> {
    println!("{}", publisher_key_fingerprint(&args.key)?);
    Ok(())
}

fn publisher_key_fingerprint(path: &Path) -> Result<String> {
    Ok(read_publisher_key(path)?.key_id)
}

fn read_publisher_key(path: &Path) -> Result<PublisherPublicKey> {
    let bytes = read_bounded(path, MAX_PUBLISHER_KEY_RECORD_BYTES)?;
    let public_key: PublisherPublicKey = serde_json::from_slice(&bytes)?;
    public_key.to_verifying_key()?;
    Ok(public_key)
}

fn transition(args: TransitionArgs) -> Result<()> {
    let previous_key = read_signing_key(&args.from_key)?;
    let next_key = read_publisher_key(&args.to_key)?;
    let transition = sign_key_transition(&args.app_id, args.sequence, &previous_key, &next_key)?;
    if let Some(parent) = args
        .out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(&transition)?;
    bytes.push(b'\n');
    write_new_file(&args.out, &bytes, 0o644).context("writing signed key transition")?;
    println!(
        "Created transition {} -> {} for {} at sequence {}",
        transition.payload.previous_key_id,
        transition.payload.next_key_id,
        transition.payload.app_id,
        transition.payload.sequence
    );
    println!("The verifier must still compare this sequence with protected local trust state.");
    Ok(())
}

fn verify_transition(args: VerifyTransitionArgs) -> Result<()> {
    let bytes = read_bounded(&args.transition, MAX_KEY_TRANSITION_BYTES)?;
    let transition: SignedKeyTransition = serde_json::from_slice(&bytes)?;
    let previous_key = read_publisher_key(&args.previous_key)?;
    let next_key = read_publisher_key(&args.next_key)?;
    verify_key_transition(
        &transition,
        &args.app_id,
        args.expected_sequence,
        &previous_key,
        &next_key,
    )?;
    println!(
        "Verified transition for {} to key {} at sequence {}",
        transition.payload.app_id, transition.payload.next_key_id, transition.payload.sequence
    );
    println!("Persist the new key and sequence atomically in protected trust state; this command does not update pins.");
    Ok(())
}

fn trust_state_init(args: TrustStateInitArgs) -> Result<()> {
    let pin_bytes = read_bounded(&args.pin, MAX_TRUST_PIN_BYTES)?;
    let pin: PublisherTrustPin = serde_json::from_slice(&pin_bytes)?;
    let state = PublisherTrustState::from_pin(&pin)?;
    if let Some(parent) = args
        .out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(&state)?;
    bytes.push(b'\n');
    write_new_file(&args.out, &bytes, 0o600).context("writing initial trust state")?;
    println!("Initialized trust state for {} at sequence 0", state.app_id);
    println!("Only initialize from a pin whose fingerprint you independently verified.");
    Ok(())
}

fn trust_state_advance(args: TrustStateAdvanceArgs) -> Result<()> {
    let state_bytes = read_bounded(&args.state, MAX_TRUST_STATE_BYTES)?;
    let state: PublisherTrustState = serde_json::from_slice(&state_bytes)?;
    state.validate()?;
    let transition_bytes = read_bounded(&args.transition, MAX_KEY_TRANSITION_BYTES)?;
    let transition: SignedKeyTransition = serde_json::from_slice(&transition_bytes)?;
    let previous_key = read_publisher_key(&args.previous_key)?;
    let next_key = read_publisher_key(&args.next_key)?;
    let next_state = advance_trust_state(&state, &transition, &previous_key, &next_key)?;
    if let Some(parent) = args
        .out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(&next_state)?;
    bytes.push(b'\n');
    write_new_file(&args.out, &bytes, 0o600).context("writing advanced trust state")?;
    println!(
        "Wrote next trust state for {} at sequence {} to {}",
        next_state.app_id,
        next_state.sequence,
        args.out.display()
    );
    println!("Install it atomically in protected local storage; this command preserves the old state file.");
    Ok(())
}

fn trust_store_init(args: TrustStoreInitArgs) -> Result<()> {
    let pin: PublisherTrustPin =
        serde_json::from_slice(&read_bounded(&args.pin, MAX_TRUST_PIN_BYTES)?)?;
    let state = OsTrustStore::default()
        .initialize(&pin)
        .context("initializing OS-backed trust state")?;
    println!(
        "Initialized OS-backed trust state for {} at transition sequence 0",
        state.app_id
    );
    println!(
        "This relies on the platform credential store; it is not a hardware rollback counter."
    );
    Ok(())
}

fn trust_store_advance(args: TrustStoreAdvanceArgs) -> Result<()> {
    let transition: SignedKeyTransition =
        serde_json::from_slice(&read_bounded(&args.transition, MAX_KEY_TRANSITION_BYTES)?)?;
    let previous_key = read_publisher_key(&args.previous_key)?;
    let next_key = read_publisher_key(&args.next_key)?;
    let state = OsTrustStore::default()
        .advance(
            &transition.payload.app_id,
            &transition,
            &previous_key,
            &next_key,
        )
        .context("advancing OS-backed trust state")?;
    println!(
        "Advanced OS-backed trust state for {} to sequence {}",
        state.app_id, state.sequence
    );
    println!("Concurrent trust-state advances must be serialized by the caller.");
    Ok(())
}

fn discover(args: DiscoverArgs) -> Result<()> {
    if args.limit == 0 || args.limit > 100 {
        bail!("discovery result limit must be between 1 and 100");
    }
    let index_url = Url::parse(&args.index).context("parsing public discovery index URL")?;
    if index_url.scheme() != "https"
        || index_url.host_str().is_none()
        || !index_url.username().is_empty()
        || index_url.password().is_some()
        || index_url.fragment().is_some()
    {
        bail!("public discovery index must use HTTPS and contain no credentials or fragment");
    }
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(30))
        .timeout_write(std::time::Duration::from_secs(10))
        .build();
    let bytes = fetch_bounded(&agent, &index_url, MAX_DISCOVERY_INDEX_BYTES)?;
    let index: PublicDiscoveryIndex =
        serde_json::from_slice(&bytes).context("parsing public discovery index")?;
    validate_discovery_index(&index)?;
    let matching = select_discovery_entries(&index, args.query.as_deref(), args.limit);
    if matching.is_empty() {
        println!(
            "No public discovery records matched. Index contents are untrusted hints, not an app catalog or publisher trust."
        );
        return Ok(());
    }

    for entry in matching {
        let origin = parse_https_origin(&entry.origin)?;
        let release_url = origin_resource_url(&origin, "release.json")?;
        let key_url = origin_resource_url(&origin, "publisher.public.json")?;
        let release: mycelium_core::SignedRelease = serde_json::from_slice(&fetch_bounded(
            &agent,
            &release_url,
            MAX_RELEASE_DESCRIPTOR_BYTES,
        )?)
        .context("parsing discovered release descriptor")?;
        let public_key: PublisherPublicKey = serde_json::from_slice(&fetch_bounded(
            &agent,
            &key_url,
            MAX_PUBLISHER_KEY_RECORD_BYTES,
        )?)
        .context("parsing discovered publisher key")?;
        release.payload.validate()?;
        if release.payload.app.id != entry.app_id || release.payload.app.name != entry.name {
            bail!(
                "discovery index metadata does not match the publisher-signed release at {}",
                origin
            );
        }
        ensure_release_origin_allowed(&release, &origin)?;
        verify_release(&release, &public_key)
            .context("verifying discovered publisher-signed release metadata")?;
        println!(
            "{}\t{}\t{}\tkey {}\trelease {}\t{}",
            release.payload.app.id,
            escape_terminal_text(&release.payload.app.name),
            escape_terminal_text(&release.payload.app.version),
            public_key.key_id,
            release.release_hash,
            origin
        );
    }
    println!(
        "Discovery results and publisher keys are not trust anchors. Independently compare a fingerprint, initialize OS trust, then explicitly add a catalog entry."
    );
    println!(
        "Only index and signed descriptor/key metadata were fetched; no Wasm artifact was downloaded or cached."
    );
    Ok(())
}

fn validate_public_discovery_origin(origin: &Url) -> Result<()> {
    let host = origin
        .host_str()
        .context("discovery origin has no hostname")?
        .to_ascii_lowercase();
    if host.parse::<IpAddr>().is_ok()
        || [
            ".localhost",
            ".local",
            ".internal",
            ".lan",
            ".home",
            ".home.arpa",
            ".test",
        ]
        .iter()
        .any(|suffix| host == suffix.trim_start_matches('.') || host.ends_with(*suffix))
    {
        bail!("public discovery records must use a public DNS hostname, not a local or literal-IP origin");
    }
    Ok(())
}

fn validate_discovery_index(index: &PublicDiscoveryIndex) -> Result<()> {
    if index.format != "mycelium.discovery-index.v0" {
        bail!("unsupported public discovery index format");
    }
    if index.entries.len() > MAX_DISCOVERY_ENTRIES {
        bail!("public discovery index exceeds {MAX_DISCOVERY_ENTRIES} entries");
    }
    let mut seen = BTreeSet::new();
    for entry in &index.entries {
        if entry.name.trim().is_empty()
            || entry.name.len() > 120
            || entry.name.chars().any(char::is_control)
            || entry.origin.len() > 1500
        {
            bail!("discovery index contains an invalid name or oversized origin");
        }
        let pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: entry.app_id.clone(),
            key_id: "0".repeat(64),
        };
        pin.validate()
            .context("discovery index contains an invalid app ID")?;
        let origin = parse_https_origin(&entry.origin)?;
        validate_public_discovery_origin(&origin)?;
        if origin.as_str() != entry.origin {
            bail!("discovery index origins must be canonical HTTPS directory URLs");
        }
        if !seen.insert((entry.app_id.clone(), origin.to_string())) {
            bail!("discovery index contains a duplicate app/origin record");
        }
    }
    Ok(())
}

fn select_discovery_entries<'a>(
    index: &'a PublicDiscoveryIndex,
    query: Option<&str>,
    limit: usize,
) -> Vec<&'a PublicDiscoveryEntry> {
    let query = query.map(str::to_lowercase);
    index
        .entries
        .iter()
        .filter(|entry| {
            query.as_ref().is_none_or(|query| {
                entry.app_id.to_lowercase().contains(query.as_str())
                    || entry.name.to_lowercase().contains(query.as_str())
            })
        })
        .take(limit)
        .collect()
}

fn escape_terminal_text(value: &str) -> String {
    value.chars().flat_map(char::escape_default).collect()
}

fn catalog(args: CatalogArgs) -> Result<()> {
    match args.command {
        CatalogCommands::Add(args) => catalog_add(args),
        CatalogCommands::List => catalog_list(),
        CatalogCommands::Remove(args) => catalog_remove(args),
        CatalogCommands::Launch(args) => catalog_launch(args),
    }
}

fn catalog_add(args: CatalogAddArgs) -> Result<()> {
    let _lock = native_catalog_lock()?;
    let trust = OsTrustStore::default()
        .load(&args.app_id)
        .context("loading OS-backed trust state before cataloging app")?
        .context(
            "initialize OS-backed trust with an independently verified publisher pin before adding a catalog shortcut",
        )?;
    let origin = parse_https_origin(&args.origin)?;
    let entry = NativeCatalogEntry::new(args.app_id, args.name, origin.as_str())?;
    OsNativeCatalog::default().add(entry.clone())?;
    println!(
        "Added {} ({}) at {} to the OS-protected native catalog",
        entry.name, entry.app_id, entry.origin
    );
    println!(
        "The catalog stores a launch location only; each launch still verifies against publisher key {} in the OS trust store.",
        trust.key_id
    );
    println!("This shortcut does not download or cache the app until you explicitly launch it.");
    Ok(())
}

fn catalog_list() -> Result<()> {
    let entries = OsNativeCatalog::default().list()?;
    if entries.is_empty() {
        println!(
            "Native catalog is empty. Add an app only after initializing its OS-backed publisher trust."
        );
        return Ok(());
    }
    let trust_store = OsTrustStore::default();
    for entry in entries {
        let trust = trust_store
            .load(&entry.app_id)
            .context("loading catalog publisher trust")?;
        match trust {
            Some(state) => println!(
                "{}\t{}\t{}\tkey {}",
                entry.app_id, entry.name, entry.origin, state.key_id
            ),
            None => println!(
                "{}\t{}\t{}\tTRUST MISSING",
                entry.app_id, entry.name, entry.origin
            ),
        }
    }
    Ok(())
}

fn catalog_remove(args: CatalogRemoveArgs) -> Result<()> {
    let _lock = native_catalog_lock()?;
    let entry = OsNativeCatalog::default().remove(&args.app_id)?;
    println!(
        "Removed {} ({}) from the native catalog; its separately stored publisher trust was left unchanged",
        entry.name,
        entry.app_id
    );
    Ok(())
}

fn catalog_launch(args: CatalogLaunchArgs) -> Result<()> {
    let entry = OsNativeCatalog::default()
        .get(&args.app_id)?
        .with_context(|| format!("app `{}` is not in the native catalog", args.app_id))?;
    OsTrustStore::default()
        .load(&entry.app_id)
        .context("loading OS-backed publisher trust before catalog launch")?
        .context("publisher trust is missing; refusing to launch catalog entry")?;
    run(RunArgs {
        release: None,
        origin: Some(entry.origin),
        key: None,
        host_binary: args.host_binary,
        pin: None,
        state: None,
        os_trust_store: true,
        release_state: args.release_state,
    })
}

fn native_catalog_lock() -> Result<std::fs::File> {
    let config_root = if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(path).join("mycelium")
    } else if let Some(path) = std::env::var_os("APPDATA") {
        PathBuf::from(path).join("Mycelium")
    } else {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .context("cannot locate the user's configuration directory")?;
        PathBuf::from(home).join(".config").join("mycelium")
    };
    fs::create_dir_all(&config_root).context("creating native catalog lock directory")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&config_root, fs::Permissions::from_mode(0o700))?;
    }
    let lock_path = config_root.join("catalog.lock");
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options
        .open(&lock_path)
        .context("opening native catalog lock")?;
    lock.lock_exclusive().context("locking native catalog")?;
    Ok(lock)
}

fn create_trust_pin(
    app_id: &str,
    public_key: &PublisherPublicKey,
    confirmed_key_id: &str,
) -> Result<PublisherTrustPin> {
    let _ = public_key.to_verifying_key()?;
    if confirmed_key_id != public_key.key_id {
        bail!("confirmed fingerprint does not match the supplied publisher key");
    }
    let pin = PublisherTrustPin {
        format: TRUST_PIN_FORMAT.into(),
        app_id: app_id.into(),
        key_id: public_key.key_id.clone(),
    };
    pin.validate()?;
    Ok(pin)
}

fn validate_project_config(config: &ProjectConfig) -> Result<()> {
    if config.format != "mycelium.project.v0" {
        bail!("unsupported project config format");
    }
    if config.abi != HOST_ABI {
        bail!("unsupported ABI `{}`", config.abi);
    }
    if config.target != "wasm32-unknown-unknown" {
        bail!("initial target is wasm32-unknown-unknown");
    }
    project_path(Path::new("."), Path::new(&config.artifact))?;
    project_path(Path::new("."), Path::new(&config.publisher_key))?;
    let placeholder = ReleasePayload {
        format: RELEASE_FORMAT.into(),
        app: config.app.clone(),
        abi: config.abi.clone(),
        target: config.target.clone(),
        artifact: ArtifactDescriptor {
            path: "app.wasm".into(),
            media_type: "application/wasm".into(),
            size: 8,
            sha256: "0".repeat(64),
        },
        capabilities: config.capabilities.clone(),
        origins: (!config.release_origins.is_empty()).then_some(config.release_origins.clone()),
    };
    placeholder.validate()?;
    Ok(())
}

fn validate_guest_module(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 8 || bytes.len() > MAX_WASM_ARTIFACT_BYTES {
        bail!("guest Wasm must be between 8 bytes and 128 MiB");
    }
    Validator::new()
        .validate_all(bytes)
        .context("invalid WebAssembly module")?;

    let mut types: Vec<Option<(Vec<ValType>, Vec<ValType>)>> = Vec::new();
    let mut function_type_indices = Vec::new();
    let mut defined_memories = 0usize;
    let mut has_memory = false;
    let mut has_start = false;
    let mut has_event = false;
    let mut has_alloc = false;
    let mut has_dealloc = false;

    for payload in WasmParser::new(0).parse_all(bytes) {
        match payload? {
            Payload::TypeSection(section) => {
                for group in section {
                    for subtype in group?.into_types() {
                        let signature = match subtype.composite_type.inner {
                            CompositeInnerType::Func(function) => {
                                Some((function.params().to_vec(), function.results().to_vec()))
                            }
                            _ => None,
                        };
                        types.push(signature);
                    }
                }
            }
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import?;
                    if import.module != mycelium_core::HOST_IMPORT_MODULE {
                        bail!("unsupported guest import module `{}`", import.module);
                    }
                    let TypeRef::Func(type_index) = import.ty else {
                        bail!(
                            "guest import {}.{} must be a function",
                            import.module,
                            import.name
                        );
                    };
                    let (params, results): (&[ValType], &[ValType]) = match import.name {
                        mycelium_core::IMPORT_LOG | mycelium_core::IMPORT_UI_SUBMIT => {
                            (&[ValType::I32, ValType::I32], &[])
                        }
                        mycelium_core::IMPORT_FRAME_SUBMIT => (
                            &[ValType::I32, ValType::I32, ValType::I32, ValType::I32],
                            &[],
                        ),
                        _ => bail!("unsupported guest import {}.{}", import.module, import.name),
                    };
                    ensure_function_signature(&types, type_index, params, results).with_context(
                        || {
                            format!(
                                "invalid guest import {}.{} signature",
                                import.module, import.name
                            )
                        },
                    )?;
                    function_type_indices.push(type_index);
                }
            }
            Payload::FunctionSection(section) => {
                for type_index in section {
                    function_type_indices.push(type_index?);
                }
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    memory?;
                    defined_memories += 1;
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export?;
                    match export.name {
                        mycelium_core::EXPORT_MEMORY if export.kind == ExternalKind::Memory => {
                            has_memory = true
                        }
                        mycelium_core::EXPORT_START if export.kind == ExternalKind::Func => {
                            has_start = true;
                            let type_index = function_type_indices
                                .get(export.index as usize)
                                .copied()
                                .context("mycelium_start export has an invalid function index")?;
                            ensure_function_signature(&types, type_index, &[], &[ValType::I32])
                                .context("mycelium_start must have signature () -> i32")?;
                        }
                        mycelium_core::EXPORT_EVENT if export.kind == ExternalKind::Func => {
                            has_event = true;
                            ensure_export_signature(
                                &types,
                                &function_type_indices,
                                export.index,
                                &[ValType::I32, ValType::I32],
                                &[],
                                export.name,
                            )?;
                        }
                        mycelium_core::EXPORT_ALLOC if export.kind == ExternalKind::Func => {
                            has_alloc = true;
                            ensure_export_signature(
                                &types,
                                &function_type_indices,
                                export.index,
                                &[ValType::I32],
                                &[ValType::I32],
                                export.name,
                            )?;
                        }
                        mycelium_core::EXPORT_DEALLOC if export.kind == ExternalKind::Func => {
                            has_dealloc = true;
                            ensure_export_signature(
                                &types,
                                &function_type_indices,
                                export.index,
                                &[ValType::I32, ValType::I32],
                                &[],
                                export.name,
                            )?;
                        }
                        mycelium_core::EXPORT_STOP if export.kind == ExternalKind::Func => {
                            ensure_export_signature(
                                &types,
                                &function_type_indices,
                                export.index,
                                &[],
                                &[],
                                export.name,
                            )?;
                        }
                        _ => bail!("unsupported guest export `{}`", export.name),
                    }
                }
            }
            Payload::StartSection { .. } => {
                bail!("module-level Wasm start sections are not supported by ABI v0");
            }
            _ => {}
        }
    }

    validate_event_export_group(has_event, has_alloc, has_dealloc)?;
    if defined_memories != 1 {
        bail!("guest must define exactly one linear memory for ABI {HOST_ABI}");
    }
    if !has_memory || !has_start {
        bail!(
            "guest must export memory and mycelium_start for ABI {}",
            HOST_ABI
        );
    }
    Ok(())
}

fn validate_event_export_group(has_event: bool, has_alloc: bool, has_dealloc: bool) -> Result<()> {
    if has_event != has_alloc || has_event != has_dealloc {
        bail!("guest must export mycelium_event, mycelium_alloc, and mycelium_dealloc together");
    }
    Ok(())
}

fn ensure_export_signature(
    types: &[Option<(Vec<ValType>, Vec<ValType>)>],
    function_type_indices: &[u32],
    function_index: u32,
    params: &[ValType],
    results: &[ValType],
    export_name: &str,
) -> Result<()> {
    let type_index = function_type_indices
        .get(function_index as usize)
        .copied()
        .with_context(|| format!("export `{export_name}` has an invalid function index"))?;
    ensure_function_signature(types, type_index, params, results)
        .with_context(|| format!("export `{export_name}` has an invalid signature"))
}

fn ensure_function_signature(
    types: &[Option<(Vec<ValType>, Vec<ValType>)>],
    type_index: u32,
    params: &[ValType],
    results: &[ValType],
) -> Result<()> {
    let Some(Some((actual_params, actual_results))) = types.get(type_index as usize) else {
        bail!("function type index does not refer to a function signature");
    };
    if actual_params != params || actual_results != results {
        bail!("function signature does not match the ABI");
    }
    Ok(())
}

fn read_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>> {
    let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {}", path.display()))?;
    if bytes.len() > max_bytes {
        bail!("{} exceeds the {max_bytes}-byte limit", path.display());
    }
    Ok(bytes)
}

fn project_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.as_os_str().is_empty() {
        bail!("project artifact path must not be empty");
    }
    if relative.is_absolute() {
        bail!("project artifact path must be relative");
    }
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        bail!("project artifact path may not contain dot or parent segments");
    }
    Ok(root.join(relative))
}

fn slugify(value: &str) -> String {
    let mut output = String::new();
    for character in value.to_ascii_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            output.push(character);
        } else if !output.ends_with('-') {
            output.push('-');
        }
    }
    output.trim_matches('-').to_owned().if_empty_then("app")
}

trait EmptyFallback {
    fn if_empty_then(self, fallback: &str) -> String;
}
impl EmptyFallback for String {
    fn if_empty_then(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.into()
        } else {
            self
        }
    }
}

static STAGING_DIRECTORY_ID: AtomicU64 = AtomicU64::new(0);

/// Read the local Ed25519 seed, rejecting broad Unix permissions before loading it.
fn read_signing_key(path: &Path) -> Result<SigningKey> {
    let metadata = fs::metadata(path)
        .with_context(|| format!("reading publisher key metadata {}", path.display()))?;
    if !metadata.is_file() {
        bail!("publisher key {} must be a regular file", path.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            bail!(
                "publisher private key {} is accessible by group or others; restrict it with chmod 600",
                path.display()
            );
        }
    }
    let seed: [u8; 32] = read_bounded(path, MAX_PRIVATE_KEY_BYTES)
        .with_context(|| format!("reading publisher key {}", path.display()))?
        .try_into()
        .map_err(|_| anyhow::anyhow!("publisher key file must contain exactly 32 raw bytes"))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Create a file exclusively, write it completely, and remove partial output on failure.
fn write_new_file(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("creating {} without overwriting", path.display()))?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error).with_context(|| format!("writing {}", path.display()));
    }
    Ok(())
}

fn path_entry_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Build a release in a staging directory and publish it only after all
/// three files have been written successfully. Existing output is never intended
/// to be replaced; the staging directory is a sibling so the final rename stays
/// on one filesystem.
fn publish_release_directory(
    output: &Path,
    wasm: &[u8],
    release: &mycelium_core::SignedRelease,
    public_key: &PublisherPublicKey,
) -> Result<PathBuf> {
    if path_entry_exists(output) {
        bail!(
            "refusing to overwrite existing release directory {}",
            output.display()
        );
    }
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = output
        .file_name()
        .context("release output must name a directory")?;
    fs::create_dir_all(parent)?;

    let staging = loop {
        let id = STAGING_DIRECTORY_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{}.mycelium-staging-{}-{id}",
            name.to_string_lossy(),
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("creating release staging directory"),
        }
    };

    let write_result = (|| -> Result<()> {
        let artifact_path = staging.join(&release.payload.artifact.path);
        let artifact_parent = artifact_path
            .parent()
            .context("artifact path must name a file in the release directory")?;
        fs::create_dir_all(artifact_parent)?;
        write_new_file(&artifact_path, wasm, 0o644)?;
        let mut release_bytes = serde_json::to_vec_pretty(release)?;
        release_bytes.push(b'\n');
        write_new_file(&staging.join("release.json"), &release_bytes, 0o644)?;
        let mut key_bytes = serde_json::to_vec_pretty(public_key)?;
        key_bytes.push(b'\n');
        write_new_file(&staging.join("publisher.public.json"), &key_bytes, 0o644)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).context("writing staged release");
    }

    if path_entry_exists(output) {
        let _ = fs::remove_dir_all(&staging);
        bail!(
            "refusing to overwrite existing release directory {}",
            output.display()
        );
    }
    if let Err(error) = fs::rename(&staging, output) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error)
            .with_context(|| format!("publishing staged release to {}", output.display()));
    }
    Ok(output.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_payload() -> ReleasePayload {
        ReleasePayload {
            format: RELEASE_FORMAT.into(),
            app: AppIdentity {
                id: "studio.demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
            },
            abi: HOST_ABI.into(),
            target: "wasm32-unknown-unknown".into(),
            artifact: ArtifactDescriptor {
                path: "app.wasm".into(),
                media_type: "application/wasm".into(),
                size: 8,
                sha256: "a".repeat(64),
            },
            capabilities: vec![],
            origins: None,
        }
    }

    #[test]
    fn public_discovery_index_is_a_bounded_locator_and_filter_only() {
        let index = PublicDiscoveryIndex {
            format: "mycelium.discovery-index.v0".into(),
            entries: vec![
                PublicDiscoveryEntry {
                    app_id: "studio.demo".into(),
                    name: "Demo".into(),
                    origin: "https://apps.example/demo/".into(),
                },
                PublicDiscoveryEntry {
                    app_id: "studio.other".into(),
                    name: "Other".into(),
                    origin: "https://other.example/app/".into(),
                },
            ],
        };
        validate_discovery_index(&index).unwrap();
        assert_eq!(select_discovery_entries(&index, Some("DEMO"), 10).len(), 1);
        assert!(select_discovery_entries(&index, Some("missing"), 10).is_empty());
        assert_eq!(escape_terminal_text("safe\u{001b}[31m"), "safe\\u{1b}[31m");

        let mut invalid = index.clone();
        invalid.entries[1].origin = "http://other.example/app/".into();
        assert!(validate_discovery_index(&invalid).is_err());
        invalid.entries[1] = invalid.entries[0].clone();
        assert!(validate_discovery_index(&invalid).is_err());
        for origin in [
            "https://127.0.0.1/",
            "https://service.local/",
            "https://router.home.arpa/",
        ] {
            assert!(validate_public_discovery_origin(&Url::parse(origin).unwrap()).is_err());
        }
        assert!(validate_public_discovery_origin(
            &Url::parse("https://publisher.example/").unwrap()
        )
        .is_ok());
    }

    fn run_args(pin: Option<PathBuf>, state: Option<PathBuf>, os_trust_store: bool) -> RunArgs {
        RunArgs {
            release: Some("release dir/release.json".into()),
            origin: None,
            key: Some("keys/publisher key.json".into()),
            host_binary: "bin/mycelium-desktop-host".into(),
            pin,
            state,
            os_trust_store,
            release_state: None,
        }
    }

    fn local_command(args: &RunArgs) -> Command {
        build_host_command(
            args,
            args.release.as_deref().unwrap(),
            args.key.as_deref().unwrap(),
        )
    }

    #[test]
    fn run_requires_exactly_one_trust_source() {
        assert!(validate_run_trust_source(&run_args(None, None, false)).is_err());
        assert!(validate_run_trust_source(&run_args(
            Some("pin.json".into()),
            Some("state.json".into()),
            false
        ))
        .is_err());
        assert!(validate_run_trust_source(&run_args(Some("pin.json".into()), None, true)).is_err());
        assert!(
            validate_run_trust_source(&run_args(None, Some("state.json".into()), true)).is_err()
        );
    }

    #[test]
    fn run_forwards_paths_without_shell_interpolation() {
        let args = run_args(Some("pins/trusted app.json".into()), None, false);
        let command = local_command(&args);
        assert_eq!(command.get_program(), args.host_binary.as_os_str());
        let forwarded: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            forwarded,
            vec![
                "--release",
                "release dir/release.json",
                "--key",
                "keys/publisher key.json",
                "--pin",
                "pins/trusted app.json",
            ]
        );
    }

    #[test]
    fn run_forwards_os_trust_store_selection() {
        let args = run_args(None, None, true);
        let command = local_command(&args);
        let forwarded: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            forwarded.last().map(String::as_str),
            Some("--os-trust-store")
        );
    }

    #[test]
    fn run_forwards_optional_release_rollback_state() {
        let mut args = run_args(Some("pins/trusted.json".into()), None, false);
        args.release_state = Some("state/release-floor.json".into());
        let forwarded: Vec<String> = local_command(&args)
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(
            forwarded.ends_with(&["--release-state".into(), "state/release-floor.json".into(),])
        );
    }

    #[test]
    fn signed_release_origins_allow_only_listed_remote_directories() {
        let mut payload = test_payload();
        payload.origins = Some(vec!["https://publisher.example/apps/demo/".into()]);
        let (release, _) = sign_release(payload, &SigningKey::from_bytes(&[8u8; 32])).unwrap();
        let selected = parse_https_origin("https://publisher.example/apps/demo").unwrap();
        assert!(ensure_release_origin_allowed(&release, &selected).is_ok());
        let mirror = parse_https_origin("https://mirror.example/apps/demo/").unwrap();
        assert!(ensure_release_origin_allowed(&release, &mirror).is_err());

        let (legacy, _) =
            sign_release(test_payload(), &SigningKey::from_bytes(&[8u8; 32])).unwrap();
        assert!(ensure_release_origin_allowed(&legacy, &mirror).is_ok());
    }

    #[test]
    fn remote_origin_requires_https_and_rejects_ambiguous_urls() {
        assert_eq!(
            parse_https_origin("https://publisher.example/apps/demo")
                .unwrap()
                .as_str(),
            "https://publisher.example/apps/demo/"
        );
        for origin in [
            "http://publisher.example/apps/demo/",
            "https://user:pass@publisher.example/apps/demo/",
            "https://publisher.example/apps/demo/?token=secret",
            "https://publisher.example/apps/demo/#fragment",
        ] {
            assert!(parse_https_origin(origin).is_err(), "must reject {origin}");
        }
    }

    #[test]
    fn remote_resource_paths_cannot_escape_the_publisher_origin() {
        let base = parse_https_origin("https://publisher.example/apps/demo/").unwrap();
        let artifact = origin_resource_url(&base, "assets/app.wasm").unwrap();
        assert_eq!(
            artifact.as_str(),
            "https://publisher.example/apps/demo/assets/app.wasm"
        );
        for path in [
            "../other.wasm",
            "/other.wasm",
            "nested//app.wasm",
            "C:/app.wasm",
            "%2e%2e/other.wasm",
        ] {
            assert!(
                origin_resource_url(&base, path).is_err(),
                "must reject {path}"
            );
        }
    }

    #[test]
    fn verify_parser_accepts_release_version_state_option() {
        assert!(Cli::try_parse_from([
            "mycelium",
            "verify",
            "--release",
            "release.json",
            "--key",
            "publisher.json",
            "--pin",
            "pin.json",
            "--release-state",
            "version-state.json",
        ])
        .is_ok());
    }

    #[test]
    fn run_parser_requires_core_paths_and_rejects_conflicting_trust_sources() {
        assert!(Cli::try_parse_from(["mycelium", "run"]).is_err());
        assert!(Cli::try_parse_from([
            "mycelium",
            "run",
            "--release",
            "r",
            "--key",
            "k",
            "--host-binary",
            "h",
            "--pin",
            "p",
            "--state",
            "s",
        ])
        .is_err());
        assert!(Cli::try_parse_from([
            "mycelium",
            "run",
            "--release",
            "r",
            "--publisher-key",
            "k",
            "--host-binary",
            "h",
            "--pin",
            "p",
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "mycelium",
            "run",
            "--origin",
            "https://publisher.example/apps/demo/",
            "--host-binary",
            "h",
            "--pin",
            "p",
            "--release-state",
            "versions.json",
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "mycelium",
            "run",
            "--release",
            "r",
            "--origin",
            "https://publisher.example/apps/demo/",
            "--host-binary",
            "h",
            "--pin",
            "p",
        ])
        .is_err());
    }

    fn test_temp_dir(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("mycelium-{label}-{}-{unique}", std::process::id()))
    }

    fn valid_project_config() -> ProjectConfig {
        ProjectConfig {
            format: "mycelium.project.v0".into(),
            app: AppIdentity {
                id: "publisher.test".into(),
                name: "Test App".into(),
                version: "0.1.0".into(),
            },
            abi: HOST_ABI.into(),
            target: "wasm32-unknown-unknown".into(),
            build: BuildSpec {
                command: None,
                args: vec![],
            },
            artifact: "build/app.wasm".into(),
            publisher_key: ".mycelium/publisher.key".into(),
            capabilities: vec![],
            release_origins: vec![],
        }
    }

    #[cfg(unix)]
    #[test]
    fn signing_key_loader_rejects_group_or_world_readable_files() {
        use std::os::unix::fs::PermissionsExt;

        let dir = test_temp_dir("private-key-mode");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("publisher.key");
        fs::write(&path, [42u8; 32]).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_signing_key(&path).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_signing_key(&path).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exclusive_file_writer_never_truncates_existing_files() {
        let dir = test_temp_dir("exclusive-write");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("important.txt");
        write_new_file(&path, b"original", 0o600).unwrap();
        assert!(write_new_file(&path, b"replacement", 0o600).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keygen_creates_private_material_restrictively_and_refuses_overwrite() {
        let dir = test_temp_dir("keygen");
        fs::create_dir_all(&dir).unwrap();
        let args = KeygenArgs {
            out: dir.join("publisher"),
        };
        keygen(KeygenArgs {
            out: args.out.clone(),
        })
        .unwrap();
        let private_path = args.out.with_extension("key");
        let public_path = args.out.with_extension("public.json");
        let private_before = fs::read(&private_path).unwrap();
        let public_before = fs::read(&public_path).unwrap();
        assert_eq!(private_before.len(), 32);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&private_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(keygen(args).is_err());
        assert_eq!(fs::read(&private_path).unwrap(), private_before);
        assert_eq!(fs::read(&public_path).unwrap(), public_before);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pin_command_writes_restrictively_and_never_replaces_a_pin() {
        let dir = test_temp_dir("pin-command");
        fs::create_dir_all(&dir).unwrap();
        let signing_key = SigningKey::from_bytes(&[23u8; 32]);
        let public_key = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
        let key_path = dir.join("publisher.public.json");
        let mut key_bytes = serde_json::to_vec_pretty(&public_key).unwrap();
        key_bytes.push(b'\n');
        fs::write(&key_path, key_bytes).unwrap();
        let pin_path = dir.join("pin.json");
        let args = PinArgs {
            app_id: "publisher.test".into(),
            key: key_path,
            confirm_key_id: public_key.key_id.clone(),
            out: pin_path.clone(),
        };

        pin(PinArgs {
            app_id: args.app_id.clone(),
            key: args.key.clone(),
            confirm_key_id: args.confirm_key_id.clone(),
            out: args.out.clone(),
        })
        .unwrap();
        let stored: PublisherTrustPin =
            serde_json::from_slice(&fs::read(&pin_path).unwrap()).unwrap();
        assert_eq!(stored.app_id, "publisher.test");
        assert_eq!(stored.key_id, public_key.key_id);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&pin_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let original = fs::read(&pin_path).unwrap();
        assert!(pin(args).is_err());
        assert_eq!(fs::read(&pin_path).unwrap(), original);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn release_publication_stages_all_files_and_refuses_existing_output() {
        let dir = test_temp_dir("release-output");
        fs::create_dir_all(&dir).unwrap();
        let wasm = b"wasm bytes";
        let key = SigningKey::from_bytes(&[31u8; 32]);
        let payload = ReleasePayload {
            format: RELEASE_FORMAT.into(),
            app: AppIdentity {
                id: "publisher.test".into(),
                name: "Test App".into(),
                version: "0.1.0".into(),
            },
            abi: HOST_ABI.into(),
            target: "wasm32-unknown-unknown".into(),
            artifact: ArtifactDescriptor {
                path: "app.wasm".into(),
                media_type: "application/wasm".into(),
                size: wasm.len() as u64,
                sha256: artifact_sha256(wasm),
            },
            capabilities: vec![],
            origins: None,
        };
        let (release, public_key) = sign_release(payload, &key).unwrap();
        let output = dir.join("release");
        assert_eq!(
            publish_release_directory(&output, wasm, &release, &public_key).unwrap(),
            output
        );
        assert_eq!(fs::read(output.join("app.wasm")).unwrap(), wasm);
        assert!(output.join("release.json").is_file());
        assert!(output.join("publisher.public.json").is_file());
        let original = fs::read(output.join("release.json")).unwrap();
        assert!(publish_release_directory(&output, b"replacement", &release, &public_key).is_err());
        assert_eq!(fs::read(output.join("release.json")).unwrap(), original);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn publish_command_verifies_release_and_atomically_copies_nested_artifact() {
        let dir = test_temp_dir("publish-command");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source");
        let destination = dir.join("webroot/apps/test/v0.1.0");
        let wasm = b"publish artifact bytes";
        let signing_key = SigningKey::from_bytes(&[39u8; 32]);
        let payload = ReleasePayload {
            format: RELEASE_FORMAT.into(),
            app: AppIdentity {
                id: "publisher.test".into(),
                name: "Test App".into(),
                version: "0.1.0".into(),
            },
            abi: HOST_ABI.into(),
            target: "wasm32-unknown-unknown".into(),
            artifact: ArtifactDescriptor {
                path: "modules/app.wasm".into(),
                media_type: "application/wasm".into(),
                size: wasm.len() as u64,
                sha256: artifact_sha256(wasm),
            },
            capabilities: vec![],
            origins: Some(vec!["https://publisher.example/apps/test/v0.1.0/".into()]),
        };
        let (release, public_key) = sign_release(payload, &signing_key).unwrap();
        publish_release_directory(&source, wasm, &release, &public_key).unwrap();

        publish(PublishArgs {
            release_dir: source.clone(),
            destination: destination.clone(),
            origin: Some("https://publisher.example/apps/test/v0.1.0".into()),
        })
        .unwrap();
        assert!(publish(PublishArgs {
            release_dir: source.clone(),
            destination: dir.join("wrong-origin"),
            origin: Some("https://mirror.example/apps/test/v0.1.0/".into()),
        })
        .is_err());
        assert_eq!(
            fs::read(destination.join("modules/app.wasm")).unwrap(),
            wasm
        );
        assert!(destination.join("release.json").is_file());
        assert!(destination.join("publisher.public.json").is_file());

        let tampered_source = dir.join("tampered");
        publish_release_directory(&tampered_source, wasm, &release, &public_key).unwrap();
        fs::write(tampered_source.join("modules/app.wasm"), b"tampered").unwrap();
        let rejected_destination = dir.join("rejected");
        assert!(publish(PublishArgs {
            release_dir: tampered_source,
            destination: rejected_destination.clone(),
            origin: None,
        })
        .is_err());
        assert!(!path_entry_exists(&rejected_destination));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verify_can_initialize_release_floor_and_reject_a_downgrade() {
        let dir = test_temp_dir("verify-release-floor");
        fs::create_dir_all(&dir).unwrap();
        let signing_key = SigningKey::from_bytes(&[77u8; 32]);
        let wasm = b"release artifact bytes";
        let make_release = |version: &str| {
            sign_release(
                ReleasePayload {
                    format: RELEASE_FORMAT.into(),
                    app: AppIdentity {
                        id: "publisher.test".into(),
                        name: "Test App".into(),
                        version: version.into(),
                    },
                    abi: HOST_ABI.into(),
                    target: "wasm32-unknown-unknown".into(),
                    artifact: ArtifactDescriptor {
                        path: "app.wasm".into(),
                        media_type: "application/wasm".into(),
                        size: wasm.len() as u64,
                        sha256: artifact_sha256(wasm),
                    },
                    capabilities: vec![],
                    origins: None,
                },
                &signing_key,
            )
            .unwrap()
        };
        let (current_release, public_key) = make_release("2.0.0");
        let pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: "publisher.test".into(),
            key_id: public_key.key_id.clone(),
        };
        let pin_path = dir.join("pin.json");
        fs::write(&pin_path, serde_json::to_vec(&pin).unwrap()).unwrap();
        let state_path = dir.join("release-version-state.json");
        let current_dir = dir.join("current");
        publish_release_directory(&current_dir, wasm, &current_release, &public_key).unwrap();
        let args_for = |release_dir: &Path| VerifyArgs {
            release: release_dir.join("release.json"),
            key: release_dir.join("publisher.public.json"),
            pin: Some(pin_path.clone()),
            state: None,
            release_state: Some(state_path.clone()),
        };
        verify(args_for(&current_dir)).unwrap();
        let saved: ReleaseVersionState =
            serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(saved.version, "2.0.0");

        let (older_release, _) = make_release("1.9.9");
        let older_dir = dir.join("older");
        publish_release_directory(&older_dir, wasm, &older_release, &public_key).unwrap();
        assert!(verify(args_for(&older_dir)).is_err());
        let after_rejected_downgrade: ReleaseVersionState =
            serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(after_rejected_downgrade, saved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bounded_stream_hashes_incrementally_and_rejects_oversize() {
        let input = b"streamed artifact";
        let mut output = Vec::new();
        let (size, digest) =
            copy_bounded_and_hash(std::io::Cursor::new(input), &mut output, input.len()).unwrap();
        assert_eq!(size, input.len() as u64);
        assert_eq!(digest, artifact_sha256(input));
        assert_eq!(output, input);

        let mut rejected_output = Vec::new();
        assert!(copy_bounded_and_hash(
            std::io::Cursor::new(input),
            &mut rejected_output,
            input.len() - 1,
        )
        .is_err());
        assert!(rejected_output.is_empty());
    }

    #[test]
    fn bounded_reader_rejects_oversized_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "mycelium-bounded-read-{}-{unique}",
            std::process::id()
        ));
        fs::write(&path, b"12345").unwrap();
        assert!(read_bounded(&path, 4).is_err());
        assert_eq!(read_bounded(&path, 5).unwrap(), b"12345");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn project_artifact_paths_must_stay_relative_to_the_project() {
        let root = Path::new("/work/app");
        assert_eq!(
            project_path(root, Path::new("build/game.wasm")).unwrap(),
            root.join("build/game.wasm")
        );
        assert!(project_path(root, Path::new("")).is_err());
        assert!(project_path(root, Path::new("../outside.wasm")).is_err());
        assert!(project_path(root, Path::new("/outside.wasm")).is_err());
    }

    #[test]
    fn fingerprint_command_value_matches_canonical_publisher_key_id() {
        let dir = test_temp_dir("fingerprint");
        fs::create_dir_all(&dir).unwrap();
        let signing_key = SigningKey::from_bytes(&[19u8; 32]);
        let public_key = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
        let path = dir.join("publisher.public.json");
        fs::write(&path, serde_json::to_vec(&public_key).unwrap()).unwrap();
        assert_eq!(publisher_key_fingerprint(&path).unwrap(), public_key.key_id);

        let mut tampered = public_key;
        tampered.key_id = "0".repeat(64);
        fs::write(&path, serde_json::to_vec(&tampered).unwrap()).unwrap();
        assert!(publisher_key_fingerprint(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn transition_commands_sign_and_check_exact_trust_state() {
        let dir = test_temp_dir("key-transition");
        fs::create_dir_all(&dir).unwrap();
        let previous_signing = SigningKey::from_bytes(&[51u8; 32]);
        let next_signing = SigningKey::from_bytes(&[52u8; 32]);
        let previous_private_path = dir.join("previous.key");
        write_new_file(&previous_private_path, &previous_signing.to_bytes(), 0o600).unwrap();

        let previous_public_path = dir.join("previous.public.json");
        let previous_public =
            PublisherPublicKey::from_verifying_key(&previous_signing.verifying_key());
        fs::write(
            &previous_public_path,
            serde_json::to_vec(&previous_public).unwrap(),
        )
        .unwrap();
        let next_public_path = dir.join("next.public.json");
        let next_public = PublisherPublicKey::from_verifying_key(&next_signing.verifying_key());
        fs::write(&next_public_path, serde_json::to_vec(&next_public).unwrap()).unwrap();
        let transition_path = dir.join("rotation.json");

        transition(TransitionArgs {
            app_id: "publisher.test".into(),
            sequence: 1,
            from_key: previous_private_path,
            to_key: next_public_path.clone(),
            out: transition_path.clone(),
        })
        .unwrap();
        verify_transition(VerifyTransitionArgs {
            transition: transition_path.clone(),
            app_id: "publisher.test".into(),
            expected_sequence: 1,
            previous_key: previous_public_path.clone(),
            next_key: next_public_path.clone(),
        })
        .unwrap();

        let pin_path = dir.join("pin.json");
        let pin_record = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: "publisher.test".into(),
            key_id: previous_public.key_id.clone(),
        };
        fs::write(&pin_path, serde_json::to_vec(&pin_record).unwrap()).unwrap();
        let state_path = dir.join("trust-state-0.json");
        trust_state_init(TrustStateInitArgs {
            pin: pin_path,
            out: state_path.clone(),
        })
        .unwrap();
        let state0: PublisherTrustState =
            serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(state0.sequence, 0);
        let state1_path = dir.join("trust-state-1.json");
        trust_state_advance(TrustStateAdvanceArgs {
            state: state_path,
            transition: transition_path.clone(),
            previous_key: previous_public_path.clone(),
            next_key: next_public_path.clone(),
            out: state1_path.clone(),
        })
        .unwrap();
        let state1: PublisherTrustState =
            serde_json::from_slice(&fs::read(&state1_path).unwrap()).unwrap();
        assert_eq!(state1.sequence, 1);
        assert_eq!(state1.key_id, next_public.key_id);
        let state2_path = dir.join("trust-state-2.json");
        assert!(trust_state_advance(TrustStateAdvanceArgs {
            state: state1_path,
            transition: transition_path.clone(),
            previous_key: previous_public_path.clone(),
            next_key: next_public_path.clone(),
            out: state2_path.clone(),
        })
        .is_err());
        assert!(!state2_path.exists());

        assert!(verify_transition(VerifyTransitionArgs {
            transition: transition_path.clone(),
            app_id: "publisher.test".into(),
            expected_sequence: 2,
            previous_key: previous_public_path,
            next_key: next_public_path,
        })
        .is_err());
        assert!(transition(TransitionArgs {
            app_id: "publisher.test".into(),
            sequence: 1,
            from_key: dir.join("previous.key"),
            to_key: dir.join("next.public.json"),
            out: transition_path,
        })
        .is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trust_pin_requires_exact_fingerprint_confirmation() {
        let signing_key = SigningKey::from_bytes(&[21u8; 32]);
        let public_key = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
        let pin =
            create_trust_pin("studio.delivery-client", &public_key, &public_key.key_id).unwrap();
        assert_eq!(pin.app_id, "studio.delivery-client");
        assert_eq!(pin.key_id, public_key.key_id);
        assert!(create_trust_pin("studio.delivery-client", &public_key, &"a".repeat(64)).is_err());
    }

    #[test]
    fn project_key_path_cannot_escape_the_project() {
        let mut config = valid_project_config();
        assert!(validate_project_config(&config).is_ok());
        config.publisher_key = "../../outside.key".into();
        assert!(validate_project_config(&config).is_err());
        config.publisher_key = "/absolute/private.key".into();
        assert!(validate_project_config(&config).is_err());
    }

    #[test]
    fn project_release_origins_are_validated_before_building() {
        let mut config = valid_project_config();
        config.release_origins = vec!["https://publisher.example/apps/demo/".into()];
        assert!(validate_project_config(&config).is_ok());
        config.release_origins = vec!["http://publisher.example/apps/demo/".into()];
        assert!(validate_project_config(&config).is_err());
        config.release_origins = vec![
            "https://publisher.example/apps/demo/".into(),
            "https://publisher.example/apps/demo/".into(),
        ];
        assert!(validate_project_config(&config).is_err());
    }

    #[test]
    fn slugify_produces_a_nonempty_ascii_suffix() {
        assert_eq!(slugify("My Existing App"), "my-existing-app");
        assert_eq!(slugify("東京"), "app");
    }

    #[test]
    fn abi_function_signature_check_is_exact() {
        let types: Vec<Option<(Vec<ValType>, Vec<ValType>)>> = vec![
            Some((vec![], vec![ValType::I32])),
            Some((vec![ValType::I32, ValType::I32], vec![])),
        ];
        let functions = vec![0, 1];
        assert!(ensure_export_signature(
            &types,
            &functions,
            0,
            &[],
            &[ValType::I32],
            "mycelium_start",
        )
        .is_ok());
        assert!(ensure_export_signature(
            &types,
            &functions,
            1,
            &[ValType::I32, ValType::I32],
            &[],
            "mycelium_event",
        )
        .is_ok());
        assert!(ensure_export_signature(
            &types,
            &functions,
            0,
            &[ValType::I32],
            &[ValType::I32],
            "mycelium_start",
        )
        .is_err());
    }

    #[test]
    fn event_delivery_exports_are_all_or_none() {
        assert!(validate_event_export_group(false, false, false).is_ok());
        assert!(validate_event_export_group(true, true, true).is_ok());
        assert!(validate_event_export_group(true, false, true).is_err());
        assert!(validate_event_export_group(false, true, false).is_err());
    }

    fn validate_wat_module(source: &str) -> Result<()> {
        let wasm = wat::parse_str(source)?;
        validate_guest_module(&wasm)
    }

    #[test]
    fn accepts_minimal_abi_v0_module_and_allowed_host_imports() {
        let minimal = r#"
            (module
              (memory (export "memory") 1)
              (func (export "mycelium_start") (result i32) i32.const 0))
        "#;
        validate_wat_module(minimal).unwrap();

        let imports_and_events = r#"
            (module
              (import "mycelium_host_v0" "log" (func (param i32 i32)))
              (import "mycelium_host_v0" "ui_submit" (func (param i32 i32)))
              (import "mycelium_host_v0" "frame_submit"
                (func (param i32 i32 i32 i32)))
              (memory (export "memory") 1)
              (func $event (param i32 i32))
              (func $alloc (param i32) (result i32) i32.const 0)
              (func $dealloc (param i32 i32))
              (export "mycelium_event" (func $event))
              (export "mycelium_alloc" (func $alloc))
              (export "mycelium_dealloc" (func $dealloc))
              (func (export "mycelium_start") (result i32) i32.const 0))
        "#;
        validate_wat_module(imports_and_events).unwrap();
    }

    #[test]
    fn rejects_modules_outside_the_abi_v0_profile() {
        let invalid_modules = [
            (
                "ambient non-Mycelium import",
                r#"(module
                    (import "wasi_snapshot_preview1" "fd_write"
                      (func (param i32) (result i32)))
                    (memory (export "memory") 1)
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
            (
                "wrong host import signature",
                r#"(module
                    (import "mycelium_host_v0" "log" (func (param i32)))
                    (memory (export "memory") 1)
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
            (
                "module-level start function",
                r#"(module
                    (memory (export "memory") 1)
                    (func $boot)
                    (start $boot)
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
            (
                "unknown guest export",
                r#"(module
                    (memory (export "memory") 1)
                    (func $helper)
                    (export "helper" (func $helper))
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
            (
                "wrong startup signature",
                r#"(module
                    (memory (export "memory") 1)
                    (func (export "mycelium_start")))"#,
            ),
            (
                "partial event-delivery export group",
                r#"(module
                    (memory (export "memory") 1)
                    (func (export "mycelium_event") (param i32 i32))
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
            (
                "multiple linear memories",
                r#"(module
                    (memory (export "memory") 1)
                    (memory 1)
                    (func (export "mycelium_start") (result i32) i32.const 0))"#,
            ),
        ];
        for (case, module) in invalid_modules {
            assert!(validate_wat_module(module).is_err(), "accepted {case}");
        }
    }

    #[test]
    fn rejects_non_wasm_artifacts_before_signing() {
        assert!(validate_guest_module(b"not wasm").is_err());
    }
}
