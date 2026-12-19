//! Minimal native reference host using the open-source egui/eframe toolkit.
//!
//! Guest text is rendered only as egui text/widgets. It is never interpreted
//! as HTML, and app identity/trust prompts remain host-owned.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Parser;
use eframe::egui;
use fs2::FileExt;
use mycelium_core::{
    next_release_version_state, verify_artifact, verify_pinned_release_artifact,
    verify_trust_state_release, PublisherPublicKey, PublisherTrustPin, PublisherTrustState,
    ReleaseVersionState, SignedRelease,
};
use mycelium_host::{
    start_os_trust_state_session, start_pinned_session, start_trust_state_session, ExecutionOutput,
    GuestSession, SubmittedFrame,
};
use mycelium_trust_store::OsTrustStore;
use serde_json::{json, Value};

const MAX_RELEASE_BYTES: u64 = 1024 * 1024;
const MAX_KEY_OR_PIN_BYTES: u64 = 16 * 1024;
const MAX_WASM_BYTES: u64 = 128 * 1024 * 1024;
const MAX_RELEASE_VERSION_STATE_BYTES: u64 = 16 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "mycelium-desktop-host",
    about = "Run a pinned Mycelium Wasm release in the experimental native egui host"
)]
struct Args {
    /// Signed release descriptor in a local release directory.
    #[arg(long)]
    release: PathBuf,
    /// Independently trusted app/key pin record (mutually exclusive with other trust sources).
    #[arg(long, conflicts_with_all = ["state", "os_trust_store"])]
    pin: Option<PathBuf>,
    /// Caller-maintained app trust-state file (not protected against local tampering or rollback).
    #[arg(long, conflicts_with_all = ["pin", "os_trust_store"])]
    state: Option<PathBuf>,
    /// Load persistent app trust state from the OS credential store.
    #[arg(long, conflicts_with_all = ["pin", "state"])]
    os_trust_store: bool,
    /// Publisher public-key record matching the pin or trust state.
    #[arg(long)]
    key: PathBuf,
    /// Optional caller-maintained SemVer rollback floor (not protected from file rollback).
    #[arg(long)]
    release_state: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let release_bytes = read_bounded(&args.release, MAX_RELEASE_BYTES)?;
    let release: SignedRelease =
        serde_json::from_slice(&release_bytes).context("parsing signed release descriptor")?;
    let pin = args
        .pin
        .as_ref()
        .map(|path| read_bounded(path, MAX_KEY_OR_PIN_BYTES))
        .transpose()?
        .map(|bytes| serde_json::from_slice::<PublisherTrustPin>(&bytes))
        .transpose()
        .context("parsing trusted publisher pin")?;
    let trust_state = args
        .state
        .as_ref()
        .map(|path| read_bounded(path, MAX_KEY_OR_PIN_BYTES))
        .transpose()?
        .map(|bytes| serde_json::from_slice::<PublisherTrustState>(&bytes))
        .transpose()
        .context("parsing publisher trust state")?;
    if pin.is_none() && trust_state.is_none() && !args.os_trust_store {
        bail!("provide exactly one of --pin, --state, or --os-trust-store");
    }
    let key: PublisherPublicKey =
        serde_json::from_slice(&read_bounded(&args.key, MAX_KEY_OR_PIN_BYTES)?)
            .context("parsing publisher public-key record")?;

    let release_dir = args
        .release
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let wasm_path = resolve_artifact(release_dir, &release.payload.artifact.path)?;
    let wasm_metadata = fs::metadata(&wasm_path).context("reading artifact metadata")?;
    if wasm_metadata.len() > MAX_WASM_BYTES {
        bail!("Wasm artifact exceeds the {MAX_WASM_BYTES} byte host limit");
    }
    if wasm_metadata.len() != release.payload.artifact.size {
        bail!("artifact size differs from the signed release descriptor");
    }
    let wasm = read_bounded(&wasm_path, MAX_WASM_BYTES)?;
    if let Some(state_path) = &args.release_state {
        check_and_update_release_version_state(
            state_path,
            &release,
            pin.as_ref(),
            trust_state.as_ref(),
            args.os_trust_store,
            &key,
            &wasm,
        )
        .context("checking and updating the release-version floor")?;
    }
    let session = if let Some(pin) = &pin {
        start_pinned_session(&release, pin, &key, &wasm)
            .context("verifying pinned release and starting guest")?
    } else if let Some(state) = &trust_state {
        start_trust_state_session(&release, state, &key, &wasm)
            .context("verifying trust-state release and starting guest")?
    } else if args.os_trust_store {
        start_os_trust_state_session(&release, &key, &wasm)
            .context("loading OS-backed trust state, verifying release, and starting guest")?
    } else {
        unreachable!("exactly one trust source was required above")
    };
    let output = session.output();
    let app_name = release.payload.app.name.clone();
    let app_id = release.payload.app.id.clone();
    let app_version = release.payload.app.version.clone();
    let publisher_trust_description = if pin.is_some() {
        "independent app/key pin"
    } else if args.os_trust_store {
        "OS credential store; no hardware rollback counter"
    } else {
        "local trust-state file; publisher-key rollback protection unavailable"
    };
    let release_version_description = if args.release_state.is_some() {
        "file-based SemVer floor; the state file itself can be rolled back"
    } else {
        "release-version rollback not enforced"
    };
    let trust_description = format!("{publisher_trust_description}; {release_version_description}");

    let app = DesktopHost::new(
        session,
        output,
        app_id.clone(),
        app_version,
        trust_description,
    );
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        &format!("{app_name} — Mycelium"),
        options,
        Box::new(move |_creation_context| Ok(Box::new(app))),
    )
    .map_err(|error| anyhow::anyhow!("running native Mycelium host window: {error:?}"))?;
    eprintln!("Mycelium host closed app {app_id}");
    Ok(())
}

fn check_and_update_release_version_state(
    state_path: &Path,
    release: &SignedRelease,
    pin: Option<&PublisherTrustPin>,
    trust_state: Option<&PublisherTrustState>,
    os_trust_store: bool,
    key: &PublisherPublicKey,
    wasm: &[u8],
) -> Result<()> {
    let parent = state_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).context("creating release-version-state directory")?;
    let mut lock_name = state_path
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

    if let Some(pin) = pin {
        verify_pinned_release_artifact(release, pin, key, wasm)
            .context("authenticating pinned release and artifact")?;
    } else if let Some(state) = trust_state {
        verify_trust_state_release(release, state, key)
            .context("authenticating release against publisher trust state")?;
        verify_artifact(release, wasm).context("verifying release artifact")?;
    } else if os_trust_store {
        let state = OsTrustStore::default()
            .load(&release.payload.app.id)
            .context("loading OS-backed publisher trust state")?
            .context("no OS-backed trust state initialized for this app")?;
        verify_trust_state_release(release, &state, key)
            .context("authenticating release against OS-backed trust state")?;
        verify_artifact(release, wasm).context("verifying release artifact")?;
    } else {
        bail!("provide exactly one publisher trust source before checking release rollback");
    }

    if !release.payload.capabilities.is_empty() {
        bail!("the reference host does not support the release's declared capabilities");
    }

    let current = if state_path.exists() {
        let bytes = read_bounded(state_path, MAX_RELEASE_VERSION_STATE_BYTES)?;
        Some(
            serde_json::from_slice::<ReleaseVersionState>(&bytes)
                .context("parsing release-version state")?,
        )
    } else {
        None
    };
    let next = next_release_version_state(release, current.as_ref())
        .context("rejecting release rollback or same-version replacement")?;
    if current.as_ref() != Some(&next) {
        persist_release_version_state(state_path, &next)?;
    }
    Ok(())
}

fn persist_release_version_state(path: &Path, state: &ReleaseVersionState) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).context("creating release-version-state directory")?;
    let mut bytes =
        serde_json::to_vec_pretty(state).context("serializing release-version state")?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_RELEASE_VERSION_STATE_BYTES {
        bail!("release-version state exceeds the {MAX_RELEASE_VERSION_STATE_BYTES} byte limit");
    }
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .context("creating staged release-version-state file")?;
    staged
        .write_all(&bytes)
        .context("writing staged release-version state")?;
    staged
        .as_file()
        .sync_all()
        .context("syncing staged release-version state")?;
    staged
        .persist(path)
        .map_err(|error| error.error)
        .context("atomically replacing release-version state")?;
    Ok(())
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {}", path.display()))?;
    if bytes.len() as u64 > limit {
        bail!("{} exceeds the {limit} byte input limit", path.display());
    }
    Ok(bytes)
}

fn resolve_artifact(release_dir: &Path, relative: &str) -> Result<PathBuf> {
    let relative_path = Path::new(relative);
    if relative_path.as_os_str().is_empty()
        || relative_path.is_absolute()
        || !relative_path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        bail!("release artifact path is not a safe relative path");
    }

    let root = release_dir
        .canonicalize()
        .context("resolving release directory")?;
    let artifact = root
        .join(relative_path)
        .canonicalize()
        .context("resolving release artifact")?;
    if !artifact.starts_with(&root) {
        bail!("release artifact resolves outside its release directory");
    }
    Ok(artifact)
}

struct DesktopHost {
    session: GuestSession,
    output: ExecutionOutput,
    app_id: String,
    app_version: String,
    trust_description: String,
    input_values: HashMap<String, String>,
    pending_events: VecDeque<String>,
    last_error: Option<String>,
    previous_frame: Option<SubmittedFrame>,
    frame_texture: Option<egui::TextureHandle>,
}

impl DesktopHost {
    fn new(
        session: GuestSession,
        output: ExecutionOutput,
        app_id: String,
        app_version: String,
        trust_description: String,
    ) -> Self {
        Self {
            session,
            output,
            app_id,
            app_version,
            trust_description,
            input_values: HashMap::new(),
            pending_events: VecDeque::new(),
            last_error: None,
            previous_frame: None,
            frame_texture: None,
        }
    }

    fn dispatch_one_pending_event(&mut self, context: &egui::Context) {
        let Some(event) = self.pending_events.pop_front() else {
            return;
        };
        match self.session.dispatch_event(&event) {
            Ok(output) => {
                self.output = output;
                self.last_error = None;
                context.request_repaint();
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                if !self.session.is_running() {
                    self.pending_events.clear();
                }
            }
        }
    }

    fn render_frame(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let Some(frame) = &self.output.frame else {
            self.previous_frame = None;
            self.frame_texture = None;
            return;
        };
        if self.previous_frame.as_ref() != Some(frame) {
            if let Some(image) = frame_to_color_image(frame) {
                self.frame_texture = Some(context.load_texture(
                    "mycelium-guest-frame",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
                self.previous_frame = Some(frame.clone());
            }
        }
        if let Some(texture) = &self.frame_texture {
            ui.image((texture.id(), texture.size_vec2()));
        }
    }
}

impl eframe::App for DesktopHost {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        let document = self
            .output
            .ui
            .as_deref()
            .and_then(|json| serde_json::from_str::<Value>(json).ok());
        let mut generated_events = Vec::new();

        egui::TopBottomPanel::top("mycelium-host-bar").show(context, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} v{} · verified against {}",
                    self.app_id, self.app_version, self.trust_description
                ));
                if ui.button("Stop guest").clicked() {
                    match self.session.stop() {
                        Ok(output) => self.output = output,
                        Err(error) => self.last_error = Some(error.to_string()),
                    }
                    self.pending_events.clear();
                }
                ui.label(if self.session.is_running() {
                    "Running"
                } else {
                    "Stopped"
                });
            });
        });

        egui::CentralPanel::default().show(context, |ui| {
            if let Some(error) = &self.last_error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            if let Some(document) = &document {
                {
                    let mut child = DesktopHostView {
                        input_values: &mut self.input_values,
                    };
                    child.render(document, ui, &mut generated_events);
                }
            } else if self.output.ui.is_none() {
                ui.label("This release did not submit structured UI output.");
            } else {
                ui.label("Host rejected an unexpected UI decode error.");
            }
            self.render_frame(ui, context);
            ui.separator();
            ui.collapsing("Guest diagnostics", |ui| {
                for log in &self.output.logs {
                    ui.label(log);
                }
            });
        });

        for event in generated_events {
            self.pending_events.push_back(event);
        }
        self.dispatch_one_pending_event(context);
    }
}

impl Drop for DesktopHost {
    fn drop(&mut self) {
        let _ = self.session.stop();
    }
}

struct DesktopHostView<'a> {
    input_values: &'a mut HashMap<String, String>,
}

impl DesktopHostView<'_> {
    fn render(&mut self, document: &Value, ui: &mut egui::Ui, events: &mut Vec<String>) {
        if let Some(title) = document.get("title").and_then(Value::as_str) {
            ui.heading(title);
        }
        let Some(elements) = document.get("elements").and_then(Value::as_array) else {
            ui.label("The guest UI has no elements list.");
            return;
        };
        for element in elements {
            match element.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(text) = element.get("text").and_then(Value::as_str) {
                        ui.label(text);
                    }
                }
                Some("button") => {
                    let id = element.get("id").and_then(Value::as_str).unwrap_or("");
                    let label = element.get("label").and_then(Value::as_str).unwrap_or("");
                    let disabled = element
                        .get("disabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if ui
                        .add_enabled(!disabled, egui::Button::new(label))
                        .clicked()
                    {
                        events.push(
                            json!({
                                "abi": "mycelium.event.v0",
                                "type": "button_activate",
                                "target_id": id
                            })
                            .to_string(),
                        );
                    }
                }
                Some("input") => {
                    let id = element.get("id").and_then(Value::as_str).unwrap_or("");
                    let label = element.get("label").and_then(Value::as_str).unwrap_or("");
                    let required = element
                        .get("required")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    ui.label(if required {
                        format!("{label} *")
                    } else {
                        label.to_owned()
                    });
                    let initial = element
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let value = self.input_values.entry(id.to_owned()).or_insert(initial);
                    let mut edit = egui::TextEdit::singleline(value);
                    if let Some(placeholder) = element.get("placeholder").and_then(Value::as_str) {
                        edit = edit.hint_text(placeholder);
                    }
                    if let Some(max_length) = element.get("max_length").and_then(Value::as_u64) {
                        edit = edit.char_limit(max_length.min(4096) as usize);
                    }
                    if ui.add(edit).changed() {
                        events.push(
                            json!({
                                "abi": "mycelium.event.v0",
                                "type": "input_change",
                                "target_id": id,
                                "value": value,
                            })
                            .to_string(),
                        );
                    }
                }
                _ => {
                    ui.label("Unsupported guest UI element");
                }
            }
        }
    }
}

fn frame_to_color_image(frame: &SubmittedFrame) -> Option<egui::ColorImage> {
    let width = usize::try_from(frame.width).ok()?;
    let height = usize::try_from(frame.height).ok()?;
    let stride = usize::try_from(frame.stride).ok()?;
    let row_bytes = width.checked_mul(4)?;
    let expected = stride.checked_mul(height)?;
    if stride < row_bytes || frame.rgba.len() != expected {
        return None;
    }
    let mut packed = Vec::with_capacity(row_bytes.checked_mul(height)?);
    for row in frame.rgba.chunks_exact(stride) {
        packed.extend_from_slice(row.get(..row_bytes)?);
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &packed,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use mycelium_core::{
        artifact_sha256, sign_release, AppIdentity, ArtifactDescriptor, CapabilityRequest,
        ReleasePayload, HOST_ABI, RELEASE_FORMAT, TRUST_PIN_FORMAT,
    };
    use mycelium_host::SubmittedFrame;
    use std::path::Path;

    #[test]
    fn rejects_traversal_and_absolute_artifact_paths() {
        for path in [
            "../outside.wasm",
            "/tmp/outside.wasm",
            "nested/../../outside.wasm",
        ] {
            assert!(
                resolve_artifact(Path::new("."), path).is_err(),
                "must reject {path}"
            );
        }
    }

    #[test]
    fn frame_renderer_strips_row_padding() {
        let frame = SubmittedFrame {
            width: 1,
            height: 2,
            stride: 8,
            rgba: vec![255, 0, 0, 255, 9, 9, 9, 9, 0, 255, 0, 255, 8, 8, 8, 8],
        };
        let image = frame_to_color_image(&frame).expect("valid padded frame");
        assert_eq!(image.size, [1, 2]);
        assert_eq!(image.pixels.len(), 2);
    }

    fn signed_release(
        version: &str,
        name: &str,
        wasm: &[u8],
        key: &SigningKey,
    ) -> (SignedRelease, PublisherPublicKey) {
        sign_release(
            ReleasePayload {
                format: RELEASE_FORMAT.into(),
                app: AppIdentity {
                    id: "publisher.test".into(),
                    name: name.into(),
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
                capabilities: Vec::<CapabilityRequest>::new(),
                origins: None,
            },
            key,
        )
        .unwrap()
    }

    #[test]
    fn release_version_floor_updates_atomically_and_rejects_downgrades() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("release-version-state.json");
        let wasm = b"verified wasm bytes";
        let signing_key = SigningKey::from_bytes(&[91u8; 32]);
        let (first, publisher_key) = signed_release("1.2.0", "Example", wasm, &signing_key);
        let pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: first.payload.app.id.clone(),
            key_id: publisher_key.key_id.clone(),
        };

        check_and_update_release_version_state(
            &state_path,
            &first,
            Some(&pin),
            None,
            false,
            &publisher_key,
            wasm,
        )
        .unwrap();
        let saved: ReleaseVersionState = serde_json::from_slice(
            &read_bounded(&state_path, MAX_RELEASE_VERSION_STATE_BYTES).unwrap(),
        )
        .unwrap();
        assert_eq!(saved.version, "1.2.0");

        let mut altered = first.clone();
        altered.payload.app.name.push_str(" altered");
        assert!(check_and_update_release_version_state(
            &state_path,
            &altered,
            Some(&pin),
            None,
            false,
            &publisher_key,
            wasm,
        )
        .is_err());
        let after_invalid_signature: ReleaseVersionState = serde_json::from_slice(
            &read_bounded(&state_path, MAX_RELEASE_VERSION_STATE_BYTES).unwrap(),
        )
        .unwrap();
        assert_eq!(after_invalid_signature, saved);

        let (older, _) = signed_release("1.1.9", "Example", wasm, &signing_key);
        assert!(check_and_update_release_version_state(
            &state_path,
            &older,
            Some(&pin),
            None,
            false,
            &publisher_key,
            wasm,
        )
        .is_err());
        let still_saved: ReleaseVersionState = serde_json::from_slice(
            &read_bounded(&state_path, MAX_RELEASE_VERSION_STATE_BYTES).unwrap(),
        )
        .unwrap();
        assert_eq!(still_saved, saved);

        let (replacement, _) = signed_release("1.2.0", "Different content", wasm, &signing_key);
        assert!(check_and_update_release_version_state(
            &state_path,
            &replacement,
            Some(&pin),
            None,
            false,
            &publisher_key,
            wasm,
        )
        .is_err());

        let (newer, _) = signed_release("1.3.0", "Example", wasm, &signing_key);
        check_and_update_release_version_state(
            &state_path,
            &newer,
            Some(&pin),
            None,
            false,
            &publisher_key,
            wasm,
        )
        .unwrap();
        let updated: ReleaseVersionState = serde_json::from_slice(
            &read_bounded(&state_path, MAX_RELEASE_VERSION_STATE_BYTES).unwrap(),
        )
        .unwrap();
        assert_eq!(updated.version, "1.3.0");
    }
}
