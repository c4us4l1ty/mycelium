use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use ed25519_dalek::SigningKey;
use mycelium_core::{
    artifact_sha256, sign_release, verify_artifact, verify_pinned_release, verify_release,
    AppIdentity, ArtifactDescriptor, CapabilityRequest, PublisherPublicKey, PublisherTrustPin,
    ReleasePayload, HOST_ABI, RELEASE_FORMAT, TRUST_PIN_FORMAT,
};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use wasmparser::{
    CompositeInnerType, ExternalKind, Parser as WasmParser, Payload, TypeRef, ValType, Validator,
};

const MAX_PROJECT_CONFIG_BYTES: usize = 1024 * 1024;
const MAX_RELEASE_DESCRIPTOR_BYTES: usize = 1024 * 1024;
const MAX_PUBLISHER_KEY_RECORD_BYTES: usize = 16 * 1024;
const MAX_TRUST_PIN_BYTES: usize = 16 * 1024;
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
    /// Verify a signature, supplied publisher key, optional pin, and artifact.
    /// Trust in the key or pin source must be established separately.
    Verify(VerifyArgs),
    /// Create a non-overwriting app/key pin after independent fingerprint confirmation.
    Pin(PinArgs),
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
struct VerifyArgs {
    #[arg(long)]
    release: PathBuf,
    #[arg(long)]
    key: PathBuf,
    /// Optional app/key binding from an independently trusted host pin file.
    #[arg(long)]
    pin: Option<PathBuf>,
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
        Commands::Verify(args) => verify(args),
        Commands::Pin(args) => pin(args),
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
    };
    let path = root.join(args.config);
    if path.exists() {
        bail!(
            "{} already exists; refusing to overwrite it",
            path.display()
        );
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&config)?;
    fs::write(&path, [bytes, b"\n".to_vec()].concat())?;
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
    if private_path.exists() || public_path.exists() {
        bail!("refusing to overwrite existing publisher key files");
    }
    if let Some(parent) = private_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let signing_key = SigningKey::generate(&mut OsRng);
    let public_key = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
    let mut private_file = secure_create(&private_path)?;
    private_file.write_all(&signing_key.to_bytes())?;
    private_file.sync_all()?;
    fs::write(
        &public_path,
        [serde_json::to_vec_pretty(&public_key)?, b"\n".to_vec()].concat(),
    )?;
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
    let seed: [u8; 32] = read_bounded(&key_path, MAX_PRIVATE_KEY_BYTES)
        .with_context(|| format!("reading publisher key {}", key_path.display()))?
        .try_into()
        .map_err(|_| anyhow::anyhow!("publisher key file must contain exactly 32 raw bytes"))?;
    let signing_key = SigningKey::from_bytes(&seed);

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
    };
    let (release, public_key) = sign_release(payload, &signing_key)?;
    let output = if args.out.is_absolute() {
        args.out
    } else {
        root.join(args.out)
    };
    fs::create_dir_all(&output)?;
    fs::write(output.join("app.wasm"), &wasm)?;
    fs::write(
        output.join("release.json"),
        [serde_json::to_vec_pretty(&release)?, b"\n".to_vec()].concat(),
    )?;
    fs::write(
        output.join("publisher.public.json"),
        [serde_json::to_vec_pretty(&public_key)?, b"\n".to_vec()].concat(),
    )?;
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
    if let Some(pin) = &pin {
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
    println!(
        "Verified {}@{}",
        release.payload.app.id, release.payload.app.version
    );
    println!("Release digest: {}", release.release_hash);
    if pin.is_some() {
        println!("The release matched the supplied app/key pin; trust in the pin's source remains external.");
    } else {
        println!(
            "No app/key pin was supplied; publisher identity is not established by this command."
        );
    }
    Ok(())
}

fn pin(args: PinArgs) -> Result<()> {
    let key_bytes = read_bounded(&args.key, MAX_PUBLISHER_KEY_RECORD_BYTES)?;
    let public_key: PublisherPublicKey = serde_json::from_slice(&key_bytes)?;
    let pin = create_trust_pin(&args.app_id, &public_key, &args.confirm_key_id)?;
    if args.out.exists() {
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
    let mut file = secure_create(&args.out)?;
    file.write_all(&serde_json::to_vec_pretty(&pin)?)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    println!("Created pin for {} with key {}", pin.app_id, pin.key_id);
    println!("Only trust this pin if you compared the fingerprint through an independent channel.");
    Ok(())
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

fn secure_create(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options
        .open(path)
        .with_context(|| format!("creating private key {}", path.display()))?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        }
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

    #[test]
    fn rejects_non_wasm_artifacts_before_signing() {
        assert!(validate_guest_module(b"not wasm").is_err());
    }
}
