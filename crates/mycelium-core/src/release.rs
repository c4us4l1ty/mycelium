use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const RELEASE_FORMAT: &str = "mycelium.release.v0";
pub const HOST_ABI: &str = "mycelium.host.v0";
pub const PUBLISHER_KEY_FORMAT: &str = "mycelium.publisher-key.v0";
pub const TRUST_PIN_FORMAT: &str = "mycelium.trust-pin.v0";
pub const TRUST_STATE_FORMAT: &str = "mycelium.trust-state.v0";
pub const RELEASE_VERSION_STATE_FORMAT: &str = "mycelium.release-version-state.v0";
pub const KEY_TRANSITION_FORMAT: &str = "mycelium.key-transition.v0";
pub const MAX_KEY_TRANSITION_SEQUENCE: u64 = 9_007_199_254_740_991;
const KEY_TRANSITION_DOMAIN: &[u8] = b"mycelium.key-transition.v0\0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppIdentity {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactDescriptor {
    /// Relative path within the publisher's release directory.
    pub path: String,
    pub media_type: String,
    pub size: u64,
    /// Lowercase hexadecimal SHA-256 digest.
    pub sha256: String,
}

/// Requested permissions, not proof that any host implements or grants them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CapabilityRequest {
    NetworkEgress { origins: Vec<String> },
    LocalStorage { quota_bytes: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasePayload {
    pub format: String,
    pub app: AppIdentity,
    pub abi: String,
    pub target: String,
    pub artifact: ArtifactDescriptor,
    pub capabilities: Vec<CapabilityRequest>,
    /// Optional publisher-controlled HTTPS release directories covered by this signature.
    /// `None` preserves verification of legacy v0 descriptors that predate origin binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origins: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureBlock {
    pub algorithm: String,
    pub key_id: String,
    /// Ed25519 signature as lowercase hexadecimal.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRelease {
    pub payload: ReleasePayload,
    /// SHA-256 of the RFC 8785 canonical payload bytes.
    pub release_hash: String,
    pub signature: SignatureBlock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublisherPublicKey {
    pub format: String,
    pub key_id: String,
    pub algorithm: String,
    /// Raw 32-byte Ed25519 public key as lowercase hexadecimal.
    pub public_key: String,
}

/// An expected app/key binding supplied by a host's independent trust store.
/// The record is not self-authenticating; its source must already be trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublisherTrustPin {
    pub format: String,
    pub app_id: String,
    pub key_id: String,
}

/// Local accepted publisher identity and last applied key-transition sequence.
/// Protect and update this state atomically; it is not self-authenticating.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublisherTrustState {
    pub format: String,
    pub app_id: String,
    pub key_id: String,
    /// Zero after pin bootstrap; incremented once per accepted key transition.
    pub sequence: u64,
}

/// Caller-maintained floor for the newest accepted signed release.
/// The state must be stored and updated atomically; it is not self-authenticating.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseVersionState {
    pub format: String,
    pub app_id: String,
    pub version: String,
    /// Release digest accepted at `version`, preventing same-version replacement.
    pub release_hash: String,
}

/// A publisher-authorized transition from one signing key to its successor.
/// `sequence` must be checked against monotonic state stored by the verifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyTransitionPayload {
    pub format: String,
    pub app_id: String,
    pub sequence: u64,
    pub previous_key_id: String,
    pub next_key_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedKeyTransition {
    pub payload: KeyTransitionPayload,
    pub signature: SignatureBlock,
}

#[derive(Debug, Error)]
pub enum ReleaseError {
    #[error("invalid release: {0}")]
    Invalid(String),
    #[error("canonical JSON error: {0}")]
    Canonical(String),
    #[error("invalid hexadecimal value: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("invalid Ed25519 public key")]
    InvalidPublicKey,
    #[error("publisher key ID does not match the trusted key")]
    KeyIdMismatch,
    #[error("release app ID does not match the host's pinned app ID")]
    AppIdentityMismatch,
    #[error("trust pin format or key identity is invalid")]
    InvalidTrustPin,
    #[error("trust state format, app identity, key identity, or sequence is invalid")]
    InvalidTrustState,
    #[error("release-version state is invalid")]
    InvalidReleaseVersionState,
    #[error("app version must be a canonical semantic version when rollback state is enabled")]
    InvalidReleaseVersion,
    #[error("release version rollback rejected: candidate {candidate} is older than accepted {accepted}")]
    ReleaseVersionRollback { accepted: String, candidate: String },
    #[error("release version {version} conflicts with the previously accepted release digest")]
    ReleaseVersionConflict { version: String },
    #[error("release hash does not match the canonical payload")]
    ReleaseHashMismatch,
    #[error("signature is not valid for this payload")]
    InvalidSignature,
    #[error("artifact size does not match the signed release")]
    ArtifactSizeMismatch,
    #[error("artifact SHA-256 does not match the signed release")]
    ArtifactDigestMismatch,
    #[error("invalid publisher key transition: {0}")]
    InvalidKeyTransition(String),
    #[error("key transition app ID does not match the expected app ID")]
    KeyTransitionAppMismatch,
    #[error("key transition does not advance the expected sequence")]
    KeyTransitionSequenceMismatch,
    #[error("key transition does not match the expected previous or next key")]
    KeyTransitionKeyMismatch,
}

impl ReleasePayload {
    pub fn validate(&self) -> Result<(), ReleaseError> {
        if self.format != RELEASE_FORMAT {
            return Err(ReleaseError::Invalid("unsupported release format".into()));
        }
        if self.abi != HOST_ABI {
            return Err(ReleaseError::Invalid("unsupported host ABI".into()));
        }
        if self.target != "wasm32-unknown-unknown" {
            return Err(ReleaseError::Invalid(
                "unsupported initial Wasm target".into(),
            ));
        }
        validate_app_id(&self.app.id)?;
        if self.app.name.trim().is_empty() || self.app.name.len() > 120 {
            return Err(ReleaseError::Invalid(
                "app name must be 1–120 UTF-8 bytes".into(),
            ));
        }
        if self.app.version.trim().is_empty() || self.app.version.len() > 64 {
            return Err(ReleaseError::Invalid(
                "app version must be 1–64 UTF-8 bytes".into(),
            ));
        }
        validate_relative_artifact_path(&self.artifact.path)?;
        if self.artifact.media_type != "application/wasm" {
            return Err(ReleaseError::Invalid(
                "initial release target must be application/wasm".into(),
            ));
        }
        if self.artifact.size == 0 || self.artifact.size > 128 * 1024 * 1024 {
            return Err(ReleaseError::Invalid(
                "artifact size is outside the 1–134217728 byte limit".into(),
            ));
        }
        if self.artifact.sha256.len() != 64
            || !self
                .artifact
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(ReleaseError::Invalid(
                "artifact SHA-256 must be 64 lowercase hexadecimal characters".into(),
            ));
        }
        if let Some(origins) = &self.origins {
            if origins.is_empty() || origins.len() > 16 {
                return Err(ReleaseError::Invalid(
                    "release origins must contain 1–16 HTTPS directory URLs".into(),
                ));
            }
            for (index, origin) in origins.iter().enumerate() {
                let parsed = url::Url::parse(origin).map_err(|_| {
                    ReleaseError::Invalid("release origin is not a valid absolute URL".into())
                })?;
                if parsed.scheme() != "https"
                    || parsed.host_str().is_none()
                    || !parsed.username().is_empty()
                    || parsed.password().is_some()
                    || parsed.query().is_some()
                    || parsed.fragment().is_some()
                    || !parsed.path().ends_with('/')
                    || parsed.as_str() != origin.as_str()
                    || origins[..index].iter().any(|previous| previous == origin)
                {
                    return Err(ReleaseError::Invalid(
                        "release origins must be unique canonical HTTPS directory URLs without credentials, query, or fragment".into(),
                    ));
                }
            }
        }
        for capability in &self.capabilities {
            match capability {
                CapabilityRequest::NetworkEgress { origins } => {
                    if origins.is_empty() || origins.len() > 64 {
                        return Err(ReleaseError::Invalid(
                            "network egress must list 1–64 exact origins".into(),
                        ));
                    }
                    if origins
                        .iter()
                        .any(|origin| !is_canonical_https_origin(origin))
                    {
                        return Err(ReleaseError::Invalid(
                            "network egress entries must be exact HTTPS origins".into(),
                        ));
                    }
                }
                CapabilityRequest::LocalStorage { quota_bytes } => {
                    if *quota_bytes == 0 || *quota_bytes > 1024 * 1024 * 1024 {
                        return Err(ReleaseError::Invalid(
                            "local storage quota must be 1–1073741824 bytes".into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

impl PublisherTrustPin {
    pub fn validate(&self) -> Result<(), ReleaseError> {
        if self.format != TRUST_PIN_FORMAT || !is_lowercase_hex(&self.key_id, 64) {
            return Err(ReleaseError::InvalidTrustPin);
        }
        validate_app_id(&self.app_id)
    }
}

impl PublisherTrustState {
    /// Initialize monotonic transition state from an independently established pin.
    pub fn from_pin(pin: &PublisherTrustPin) -> Result<Self, ReleaseError> {
        pin.validate()?;
        Ok(Self {
            format: TRUST_STATE_FORMAT.into(),
            app_id: pin.app_id.clone(),
            key_id: pin.key_id.clone(),
            sequence: 0,
        })
    }

    pub fn validate(&self) -> Result<(), ReleaseError> {
        if self.format != TRUST_STATE_FORMAT
            || !is_lowercase_hex(&self.key_id, 64)
            || self.sequence > MAX_KEY_TRANSITION_SEQUENCE
            || validate_app_id(&self.app_id).is_err()
        {
            return Err(ReleaseError::InvalidTrustState);
        }
        Ok(())
    }
}

impl ReleaseVersionState {
    /// Create an initial floor from an independently verified release.
    pub fn from_verified_release(release: &SignedRelease) -> Result<Self, ReleaseError> {
        release.payload.validate()?;
        parse_canonical_version(&release.payload.app.version)?;
        if !is_lowercase_hex(&release.release_hash, 64) {
            return Err(ReleaseError::InvalidReleaseVersionState);
        }
        Ok(Self {
            format: RELEASE_VERSION_STATE_FORMAT.into(),
            app_id: release.payload.app.id.clone(),
            version: release.payload.app.version.clone(),
            release_hash: release.release_hash.clone(),
        })
    }

    pub fn validate(&self) -> Result<(), ReleaseError> {
        if self.format != RELEASE_VERSION_STATE_FORMAT
            || validate_app_id(&self.app_id).is_err()
            || !is_lowercase_hex(&self.release_hash, 64)
            || parse_canonical_version(&self.version).is_err()
        {
            return Err(ReleaseError::InvalidReleaseVersionState);
        }
        Ok(())
    }
}

/// Reject a release older than the caller-maintained accepted release floor.
/// A state file can itself be rolled back unless stored in a protected monotonic system.
pub fn check_release_version(
    release: &SignedRelease,
    state: &ReleaseVersionState,
) -> Result<(), ReleaseError> {
    state.validate()?;
    release.payload.validate()?;
    if release.payload.app.id != state.app_id {
        return Err(ReleaseError::AppIdentityMismatch);
    }
    let current = parse_canonical_version(&state.version)?;
    let candidate = parse_canonical_version(&release.payload.app.version)?;
    match candidate.cmp(&current) {
        std::cmp::Ordering::Less => {
            return Err(ReleaseError::ReleaseVersionRollback {
                accepted: state.version.clone(),
                candidate: release.payload.app.version.clone(),
            });
        }
        std::cmp::Ordering::Equal if release.release_hash != state.release_hash => {
            return Err(ReleaseError::ReleaseVersionConflict {
                version: state.version.clone(),
            });
        }
        _ => {}
    }
    Ok(())
}

/// Compute the next release floor after the caller has authenticated the release
/// and verified its artifact. Equal version+digest is idempotent; lower versions
/// and same-version replacements are rejected.
pub fn next_release_version_state(
    release: &SignedRelease,
    current: Option<&ReleaseVersionState>,
) -> Result<ReleaseVersionState, ReleaseError> {
    let next = ReleaseVersionState::from_verified_release(release)?;
    if let Some(current) = current {
        check_release_version(release, current)?;
        if next.version == current.version {
            return Ok(current.clone());
        }
    }
    Ok(next)
}

fn parse_canonical_version(value: &str) -> Result<semver::Version, ReleaseError> {
    let version = semver::Version::parse(value).map_err(|_| ReleaseError::InvalidReleaseVersion)?;
    if version.to_string() != value {
        return Err(ReleaseError::InvalidReleaseVersion);
    }
    Ok(version)
}

impl PublisherPublicKey {
    pub fn from_verifying_key(key: &VerifyingKey) -> Self {
        let bytes = key.to_bytes();
        Self {
            format: PUBLISHER_KEY_FORMAT.into(),
            key_id: key_id(&bytes),
            algorithm: "Ed25519".into(),
            public_key: hex::encode(bytes),
        }
    }

    pub fn to_verifying_key(&self) -> Result<VerifyingKey, ReleaseError> {
        if self.format != PUBLISHER_KEY_FORMAT || self.algorithm != "Ed25519" {
            return Err(ReleaseError::Invalid(
                "unsupported publisher key format or algorithm".into(),
            ));
        }
        if !is_lowercase_hex(&self.public_key, 64) {
            return Err(ReleaseError::InvalidPublicKey);
        }
        let raw: [u8; 32] = hex::decode(&self.public_key)?
            .try_into()
            .map_err(|_| ReleaseError::InvalidPublicKey)?;
        let key = VerifyingKey::from_bytes(&raw).map_err(|_| ReleaseError::InvalidPublicKey)?;
        if key_id(&raw) != self.key_id {
            return Err(ReleaseError::KeyIdMismatch);
        }
        Ok(key)
    }
}

pub fn artifact_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn release_digest(payload: &ReleasePayload) -> Result<Vec<u8>, ReleaseError> {
    payload.validate()?;
    let canonical =
        serde_jcs::to_vec(payload).map_err(|error| ReleaseError::Canonical(error.to_string()))?;
    Ok(Sha256::digest(canonical).to_vec())
}

pub fn sign_release(
    payload: ReleasePayload,
    key: &SigningKey,
) -> Result<(SignedRelease, PublisherPublicKey), ReleaseError> {
    payload.validate()?;
    let canonical =
        serde_jcs::to_vec(&payload).map_err(|error| ReleaseError::Canonical(error.to_string()))?;
    let digest = Sha256::digest(&canonical);
    let signature = key.sign(&canonical);
    let publisher = PublisherPublicKey::from_verifying_key(&key.verifying_key());
    let release = SignedRelease {
        payload,
        release_hash: hex::encode(digest),
        signature: SignatureBlock {
            algorithm: "Ed25519".into(),
            key_id: publisher.key_id.clone(),
            value: hex::encode(signature.to_bytes()),
        },
    };
    Ok((release, publisher))
}

pub fn verify_release(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
) -> Result<(), ReleaseError> {
    release.payload.validate()?;
    if release.signature.algorithm != "Ed25519" || release.signature.key_id != trusted_key.key_id {
        return Err(ReleaseError::KeyIdMismatch);
    }
    let canonical = serde_jcs::to_vec(&release.payload)
        .map_err(|error| ReleaseError::Canonical(error.to_string()))?;
    let actual_hash = hex::encode(Sha256::digest(&canonical));
    if actual_hash != release.release_hash {
        return Err(ReleaseError::ReleaseHashMismatch);
    }
    if !is_lowercase_hex(&release.signature.value, 128) {
        return Err(ReleaseError::InvalidSignature);
    }
    let signature_bytes: [u8; 64] = hex::decode(&release.signature.value)?
        .try_into()
        .map_err(|_| ReleaseError::InvalidSignature)?;
    let signature = Signature::from_bytes(&signature_bytes);
    trusted_key
        .to_verifying_key()?
        .verify(&canonical, &signature)
        .map_err(|_| ReleaseError::InvalidSignature)
}

/// Sign a sequence-numbered publisher key rotation with the currently trusted key.
/// Sequence 1 is the first rotation; verifiers must track the next expected value
/// in protected monotonic state and must not accept a caller-selected sequence.
pub fn sign_key_transition(
    app_id: &str,
    sequence: u64,
    previous_key: &SigningKey,
    next_key: &PublisherPublicKey,
) -> Result<SignedKeyTransition, ReleaseError> {
    validate_app_id(app_id)?;
    if sequence == 0 || sequence > MAX_KEY_TRANSITION_SEQUENCE {
        return Err(ReleaseError::InvalidKeyTransition(
            "sequence must be between 1 and the maximum interoperable JSON integer".into(),
        ));
    }
    let previous_public = PublisherPublicKey::from_verifying_key(&previous_key.verifying_key());
    next_key.to_verifying_key()?;
    if previous_public.key_id == next_key.key_id {
        return Err(ReleaseError::InvalidKeyTransition(
            "new publisher key must differ from the current key".into(),
        ));
    }
    let payload = KeyTransitionPayload {
        format: KEY_TRANSITION_FORMAT.into(),
        app_id: app_id.into(),
        sequence,
        previous_key_id: previous_public.key_id.clone(),
        next_key_id: next_key.key_id.clone(),
    };
    let canonical =
        serde_jcs::to_vec(&payload).map_err(|error| ReleaseError::Canonical(error.to_string()))?;
    let mut signing_bytes = KEY_TRANSITION_DOMAIN.to_vec();
    signing_bytes.extend_from_slice(&canonical);
    let signature = previous_key.sign(&signing_bytes);
    Ok(SignedKeyTransition {
        payload,
        signature: SignatureBlock {
            algorithm: "Ed25519".into(),
            key_id: previous_public.key_id,
            value: hex::encode(signature.to_bytes()),
        },
    })
}

/// Verify a key transition against the app, current key, candidate successor,
/// and exact next sequence held by the verifier's independent trust state.
pub fn verify_key_transition(
    transition: &SignedKeyTransition,
    app_id: &str,
    expected_sequence: u64,
    previous_key: &PublisherPublicKey,
    next_key: &PublisherPublicKey,
) -> Result<(), ReleaseError> {
    validate_app_id(&transition.payload.app_id)?;
    if transition.payload.format != KEY_TRANSITION_FORMAT {
        return Err(ReleaseError::InvalidKeyTransition(
            "unsupported transition format".into(),
        ));
    }
    if transition.payload.app_id != app_id {
        return Err(ReleaseError::KeyTransitionAppMismatch);
    }
    if expected_sequence == 0
        || expected_sequence > MAX_KEY_TRANSITION_SEQUENCE
        || transition.payload.sequence != expected_sequence
    {
        return Err(ReleaseError::KeyTransitionSequenceMismatch);
    }
    previous_key.to_verifying_key()?;
    next_key.to_verifying_key()?;
    if transition.payload.previous_key_id != previous_key.key_id
        || transition.signature.key_id != previous_key.key_id
        || transition.payload.next_key_id != next_key.key_id
        || previous_key.key_id == next_key.key_id
    {
        return Err(ReleaseError::KeyTransitionKeyMismatch);
    }
    if transition.signature.algorithm != "Ed25519"
        || !is_lowercase_hex(&transition.signature.value, 128)
    {
        return Err(ReleaseError::InvalidSignature);
    }
    let canonical = serde_jcs::to_vec(&transition.payload)
        .map_err(|error| ReleaseError::Canonical(error.to_string()))?;
    let mut signing_bytes = KEY_TRANSITION_DOMAIN.to_vec();
    signing_bytes.extend_from_slice(&canonical);
    let signature_bytes: [u8; 64] = hex::decode(&transition.signature.value)?
        .try_into()
        .map_err(|_| ReleaseError::InvalidSignature)?;
    previous_key
        .to_verifying_key()?
        .verify(&signing_bytes, &Signature::from_bytes(&signature_bytes))
        .map_err(|_| ReleaseError::InvalidSignature)
}

/// Validate and apply exactly the next authorized key transition to a trust-state value.
/// Persist the returned state atomically in a protected store; this function itself
/// does not provide storage, anti-rollback hardware, or concurrent-update protection.
pub fn advance_trust_state(
    state: &PublisherTrustState,
    transition: &SignedKeyTransition,
    previous_key: &PublisherPublicKey,
    next_key: &PublisherPublicKey,
) -> Result<PublisherTrustState, ReleaseError> {
    state.validate()?;
    if state.key_id != previous_key.key_id {
        return Err(ReleaseError::KeyTransitionKeyMismatch);
    }
    let expected_sequence = state
        .sequence
        .checked_add(1)
        .ok_or(ReleaseError::KeyTransitionSequenceMismatch)?;
    if expected_sequence > MAX_KEY_TRANSITION_SEQUENCE {
        return Err(ReleaseError::KeyTransitionSequenceMismatch);
    }
    verify_key_transition(
        transition,
        &state.app_id,
        expected_sequence,
        previous_key,
        next_key,
    )?;
    Ok(PublisherTrustState {
        format: TRUST_STATE_FORMAT.into(),
        app_id: state.app_id.clone(),
        key_id: next_key.key_id.clone(),
        sequence: expected_sequence,
    })
}

/// Verify a release using the active publisher identity in local trust state.
/// This checks publisher authenticity, not release rollback policy.
pub fn verify_trust_state_release(
    release: &SignedRelease,
    state: &PublisherTrustState,
    trusted_key: &PublisherPublicKey,
) -> Result<(), ReleaseError> {
    state.validate()?;
    if release.payload.app.id != state.app_id {
        return Err(ReleaseError::AppIdentityMismatch);
    }
    if state.key_id != trusted_key.key_id || state.key_id != release.signature.key_id {
        return Err(ReleaseError::KeyIdMismatch);
    }
    verify_release(release, trusted_key)
}

/// Verify the bytes referenced by an already parsed release descriptor.
/// Call [`verify_release`] with an independently trusted publisher key as well;
/// this function only checks the artifact commitment and does not authenticate it.
pub fn verify_artifact(release: &SignedRelease, artifact: &[u8]) -> Result<(), ReleaseError> {
    verify_artifact_commitment(release, artifact.len() as u64, &artifact_sha256(artifact))
}

/// Verify a streaming artifact's byte count and lowercase SHA-256 digest without
/// retaining the artifact in memory. The release signature must be authenticated
/// separately before relying on this check.
pub fn verify_artifact_commitment(
    release: &SignedRelease,
    actual_size: u64,
    actual_sha256: &str,
) -> Result<(), ReleaseError> {
    release.payload.validate()?;
    if actual_size != release.payload.artifact.size {
        return Err(ReleaseError::ArtifactSizeMismatch);
    }
    if actual_sha256 != release.payload.artifact.sha256 {
        return Err(ReleaseError::ArtifactDigestMismatch);
    }
    Ok(())
}

/// Verify the publisher signature and the exact artifact bytes as one operation.
pub fn verify_release_artifact(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    artifact: &[u8],
) -> Result<(), ReleaseError> {
    verify_release(release, trusted_key)?;
    verify_artifact(release, artifact)
}

/// Verify app identity, publisher key pin, and signature without reading artifact bytes.
/// The pin must come from a trust source independent of the release itself.
pub fn verify_pinned_release(
    release: &SignedRelease,
    pin: &PublisherTrustPin,
    trusted_key: &PublisherPublicKey,
) -> Result<(), ReleaseError> {
    pin.validate()?;
    if release.payload.app.id != pin.app_id {
        return Err(ReleaseError::AppIdentityMismatch);
    }
    if pin.key_id != trusted_key.key_id || pin.key_id != release.signature.key_id {
        return Err(ReleaseError::KeyIdMismatch);
    }
    verify_release(release, trusted_key)
}

/// Verify app identity, publisher key pin, signature, and artifact bytes.
pub fn verify_pinned_release_artifact(
    release: &SignedRelease,
    pin: &PublisherTrustPin,
    trusted_key: &PublisherPublicKey,
    artifact: &[u8],
) -> Result<(), ReleaseError> {
    verify_pinned_release(release, pin, trusted_key)?;
    verify_artifact(release, artifact)
}

fn key_id(raw_public_key: &[u8; 32]) -> String {
    hex::encode(Sha256::digest(raw_public_key))
}

fn is_lowercase_hex(value: &str, expected_length: usize) -> bool {
    value.len() == expected_length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn validate_app_id(id: &str) -> Result<(), ReleaseError> {
    if id.len() < 3 || id.len() > 128 || !id.contains('.') {
        return Err(ReleaseError::Invalid(
            "app ID must be publisher-qualified and 3–128 bytes".into(),
        ));
    }
    let valid = id.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && part.as_bytes()[0].is_ascii_lowercase()
    });
    if !valid {
        return Err(ReleaseError::Invalid(
            "app ID segments must use lowercase ASCII letters, digits, or hyphens".into(),
        ));
    }
    Ok(())
}

fn validate_relative_artifact_path(path: &str) -> Result<(), ReleaseError> {
    if path.is_empty()
        || path.len() > 240
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || !path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte))
    {
        return Err(ReleaseError::Invalid(
            "artifact path must be a short relative URL path using ASCII characters".into(),
        ));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(ReleaseError::Invalid(
            "artifact path contains an empty, dot, or parent segment".into(),
        ));
    }
    Ok(())
}

fn is_canonical_https_origin(origin: &str) -> bool {
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.origin().ascii_serialization() == origin
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload() -> ReleasePayload {
        ReleasePayload {
            format: RELEASE_FORMAT.into(),
            app: AppIdentity {
                id: "studio.delivery-client".into(),
                name: "Delivery Client".into(),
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

    fn signed_version(version: &str, app_name: &str) -> (SignedRelease, PublisherPublicKey) {
        let mut payload = payload();
        payload.app.version = version.into();
        payload.app.name = app_name.into();
        sign_release(payload, &SigningKey::from_bytes(&[12u8; 32])).unwrap()
    }

    #[test]
    fn release_version_state_accepts_higher_and_idempotent_releases() {
        let (first, key) = signed_version("1.2.3", "Delivery Client");
        let state = ReleaseVersionState::from_verified_release(&first).unwrap();
        let (next, _) = signed_version("1.3.0", "Delivery Client");
        verify_release(&next, &key).unwrap();
        let advanced = next_release_version_state(&next, Some(&state)).unwrap();
        assert_eq!(advanced.version, "1.3.0");
        assert_eq!(
            next_release_version_state(&first, Some(&state)).unwrap(),
            state
        );
    }

    #[test]
    fn release_version_state_rejects_downgrades_and_same_version_replacements() {
        let (first, _) = signed_version("2.0.0", "Delivery Client");
        let state = ReleaseVersionState::from_verified_release(&first).unwrap();
        let (older, _) = signed_version("1.9.9", "Delivery Client");
        assert!(matches!(
            check_release_version(&older, &state),
            Err(ReleaseError::ReleaseVersionRollback { .. })
        ));
        let (replacement, _) = signed_version("2.0.0", "Different signed content");
        assert!(matches!(
            check_release_version(&replacement, &state),
            Err(ReleaseError::ReleaseVersionConflict { .. })
        ));
    }

    #[test]
    fn release_version_state_requires_canonical_semver() {
        let (release, _) = signed_version("release-two", "Delivery Client");
        assert!(matches!(
            ReleaseVersionState::from_verified_release(&release),
            Err(ReleaseError::InvalidReleaseVersion)
        ));
    }

    #[test]
    fn release_origins_are_optional_and_must_be_unique_canonical_https_directories() {
        let mut release_payload = payload();
        assert!(release_payload.validate().is_ok());
        release_payload.origins = Some(vec!["https://publisher.example/apps/demo/".into()]);
        assert!(release_payload.validate().is_ok());

        for invalid in [
            vec![],
            vec!["http://publisher.example/apps/demo/".into()],
            vec!["https://publisher.example/apps/demo".into()],
            vec!["https://user@publisher.example/apps/demo/".into()],
            vec!["https://publisher.example/apps/demo/?version=1".into()],
            vec!["https://publisher.example/apps/demo/#fragment".into()],
            vec![
                "https://publisher.example/apps/demo/".into(),
                "https://publisher.example/apps/demo/".into(),
            ],
        ] {
            let mut release_payload = payload();
            release_payload.origins = Some(invalid);
            assert!(release_payload.validate().is_err());
        }
    }

    #[test]
    fn legacy_release_payload_without_origins_still_deserializes_and_verifies() {
        let mut value = serde_json::to_value(payload()).unwrap();
        value.as_object_mut().unwrap().remove("origins");
        let legacy: ReleasePayload = serde_json::from_value(value).unwrap();
        assert_eq!(legacy.origins, None);
        let (release, key) = sign_release(legacy, &SigningKey::from_bytes(&[7u8; 32])).unwrap();
        verify_release(&release, &key).unwrap();
        assert!(!serde_json::to_value(release.payload)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("origins"));
    }

    #[test]
    fn signs_and_verifies_a_release_using_canonical_payload_bytes() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let (release, public_key) = sign_release(payload(), &key).unwrap();
        verify_release(&release, &public_key).unwrap();
    }

    #[test]
    fn rejects_payload_tampering() {
        let key = SigningKey::from_bytes(&[9u8; 32]);
        let (mut release, public_key) = sign_release(payload(), &key).unwrap();
        release.payload.app.name.push_str(" clone");
        assert!(matches!(
            verify_release(&release, &public_key),
            Err(ReleaseError::ReleaseHashMismatch)
        ));
    }

    #[test]
    fn pdf_is_not_a_release_target_or_artifact_type() {
        let mut pdf_target = payload();
        pdf_target.target = "application/pdf".into();
        assert!(matches!(
            pdf_target.validate(),
            Err(ReleaseError::Invalid(message)) if message == "unsupported initial Wasm target"
        ));

        let mut pdf_artifact = payload();
        pdf_artifact.artifact.media_type = "application/pdf".into();
        assert!(matches!(
            pdf_artifact.validate(),
            Err(ReleaseError::Invalid(message)) if message == "initial release target must be application/wasm"
        ));
    }

    #[test]
    fn rejects_parent_paths_and_non_https_capabilities() {
        let mut invalid = payload();
        invalid.artifact.path = "../outside.wasm".into();
        assert!(invalid.validate().is_err());
        let mut invalid = payload();
        invalid.capabilities.push(CapabilityRequest::NetworkEgress {
            origins: vec!["http://api.example".into()],
        });
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn rejects_a_release_signed_by_a_different_publisher_key() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let other_key = SigningKey::from_bytes(&[8u8; 32]);
        let (release, _) = sign_release(payload(), &signing_key).unwrap();
        let wrong_publisher = PublisherPublicKey::from_verifying_key(&other_key.verifying_key());
        assert!(matches!(
            verify_release(&release, &wrong_publisher),
            Err(ReleaseError::KeyIdMismatch)
        ));
    }

    #[test]
    fn rejects_a_corrupted_signature() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let (mut release, publisher) = sign_release(payload(), &signing_key).unwrap();
        release.signature.value = hex::encode([0u8; 64]);
        assert!(matches!(
            verify_release(&release, &publisher),
            Err(ReleaseError::InvalidSignature)
        ));
    }

    #[test]
    fn canonical_digest_is_independent_of_json_object_key_order() {
        let first = serde_json::from_str::<ReleasePayload>(r#"{
            "format":"mycelium.release.v0",
            "app":{"id":"studio.delivery-client","name":"Delivery Client","version":"0.1.0"},
            "abi":"mycelium.host.v0","target":"wasm32-unknown-unknown",
            "artifact":{"path":"app.wasm","media_type":"application/wasm","size":8,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
            "capabilities":[]
        }"#).unwrap();
        let reordered = serde_json::from_str::<ReleasePayload>(r#"{
            "capabilities":[],
            "artifact":{"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":8,"media_type":"application/wasm","path":"app.wasm"},
            "target":"wasm32-unknown-unknown","abi":"mycelium.host.v0",
            "app":{"version":"0.1.0","name":"Delivery Client","id":"studio.delivery-client"},
            "format":"mycelium.release.v0"
        }"#).unwrap();
        assert_eq!(
            release_digest(&first).unwrap(),
            release_digest(&reordered).unwrap()
        );
    }

    #[test]
    fn publisher_key_rejects_noncanonical_uppercase_hex() {
        let signing_key = SigningKey::from_bytes(&[0xabu8; 32]);
        let mut publisher = PublisherPublicKey::from_verifying_key(&signing_key.verifying_key());
        publisher.public_key.make_ascii_uppercase();
        assert!(matches!(
            publisher.to_verifying_key(),
            Err(ReleaseError::InvalidPublicKey)
        ));
    }

    #[test]
    fn hex_fields_require_lowercase_canonical_encoding() {
        assert!(is_lowercase_hex("0123abcdef", 10));
        assert!(!is_lowercase_hex("0123ABCDEF", 10));
        assert!(!is_lowercase_hex("0123abcdeg", 10));
        assert!(!is_lowercase_hex("0123abcd", 10));
    }

    #[test]
    fn pinned_verification_binds_app_id_key_and_artifact() {
        let bytes = b"pinned release artifact";
        let mut payload = payload();
        payload.artifact.size = bytes.len() as u64;
        payload.artifact.sha256 = artifact_sha256(bytes);
        let key = SigningKey::from_bytes(&[13u8; 32]);
        let (release, publisher) = sign_release(payload, &key).unwrap();
        let pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: release.payload.app.id.clone(),
            key_id: publisher.key_id.clone(),
        };
        verify_pinned_release_artifact(&release, &pin, &publisher, bytes).unwrap();

        let mut wrong_app_pin = pin.clone();
        wrong_app_pin.app_id = "studio.other-app".into();
        assert!(matches!(
            verify_pinned_release_artifact(&release, &wrong_app_pin, &publisher, bytes),
            Err(ReleaseError::AppIdentityMismatch)
        ));

        let other_key = SigningKey::from_bytes(&[14u8; 32]);
        let other_publisher = PublisherPublicKey::from_verifying_key(&other_key.verifying_key());
        let mut wrong_key_pin = pin.clone();
        wrong_key_pin.key_id = other_publisher.key_id;
        assert!(matches!(
            verify_pinned_release_artifact(&release, &wrong_key_pin, &publisher, bytes),
            Err(ReleaseError::KeyIdMismatch)
        ));

        let mut malformed_pin = pin;
        malformed_pin.key_id = "not-a-sha256".into();
        assert!(matches!(
            verify_pinned_release(&release, &malformed_pin, &publisher),
            Err(ReleaseError::InvalidTrustPin)
        ));
    }

    #[test]
    fn key_transition_is_bound_to_app_keys_and_monotonic_sequence() {
        let current_signing = SigningKey::from_bytes(&[41u8; 32]);
        let next_signing = SigningKey::from_bytes(&[42u8; 32]);
        let other_signing = SigningKey::from_bytes(&[43u8; 32]);
        let current = PublisherPublicKey::from_verifying_key(&current_signing.verifying_key());
        let next = PublisherPublicKey::from_verifying_key(&next_signing.verifying_key());
        let other = PublisherPublicKey::from_verifying_key(&other_signing.verifying_key());

        let transition =
            sign_key_transition("studio.delivery-client", 1, &current_signing, &next).unwrap();
        verify_key_transition(&transition, "studio.delivery-client", 1, &current, &next).unwrap();
        assert!(matches!(
            verify_key_transition(&transition, "studio.other-app", 1, &current, &next),
            Err(ReleaseError::KeyTransitionAppMismatch)
        ));
        assert!(matches!(
            verify_key_transition(&transition, "studio.delivery-client", 2, &current, &next),
            Err(ReleaseError::KeyTransitionSequenceMismatch)
        ));
        assert!(matches!(
            verify_key_transition(&transition, "studio.delivery-client", 1, &other, &next),
            Err(ReleaseError::KeyTransitionKeyMismatch)
        ));
        assert!(matches!(
            verify_key_transition(&transition, "studio.delivery-client", 1, &current, &other),
            Err(ReleaseError::KeyTransitionKeyMismatch)
        ));

        let mut tampered = transition.clone();
        tampered.signature.value = hex::encode([0u8; 64]);
        assert!(matches!(
            verify_key_transition(&tampered, "studio.delivery-client", 1, &current, &next),
            Err(ReleaseError::InvalidSignature)
        ));
        assert!(sign_key_transition("studio.delivery-client", 0, &current_signing, &next).is_err());
    }

    #[test]
    fn trust_state_advances_exactly_once_and_authenticates_active_key() {
        let current_signing = SigningKey::from_bytes(&[61u8; 32]);
        let next_signing = SigningKey::from_bytes(&[62u8; 32]);
        let current = PublisherPublicKey::from_verifying_key(&current_signing.verifying_key());
        let next = PublisherPublicKey::from_verifying_key(&next_signing.verifying_key());
        let pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: "studio.delivery-client".into(),
            key_id: current.key_id.clone(),
        };
        let initial_state = PublisherTrustState::from_pin(&pin).unwrap();
        assert_eq!(initial_state.sequence, 0);
        let transition = sign_key_transition(&pin.app_id, 1, &current_signing, &next).unwrap();
        let advanced = advance_trust_state(&initial_state, &transition, &current, &next).unwrap();
        assert_eq!(advanced.sequence, 1);
        assert_eq!(advanced.key_id, next.key_id);
        assert!(matches!(
            advance_trust_state(&advanced, &transition, &current, &next),
            Err(ReleaseError::KeyTransitionKeyMismatch)
                | Err(ReleaseError::KeyTransitionSequenceMismatch)
        ));

        let mut release_payload = payload();
        release_payload.app.id = pin.app_id.clone();
        let (release, _) = sign_release(release_payload, &next_signing).unwrap();
        verify_trust_state_release(&release, &advanced, &next).unwrap();
        assert!(verify_trust_state_release(&release, &advanced, &current).is_err());

        let mut malformed_state = advanced;
        malformed_state.key_id = "bad-key-id".into();
        assert!(matches!(
            malformed_state.validate(),
            Err(ReleaseError::InvalidTrustState)
        ));
    }

    #[test]
    fn verifies_artifact_size_and_digest_after_signature() {
        let bytes = b"test wasm";
        let mut payload = payload();
        payload.artifact.size = bytes.len() as u64;
        payload.artifact.sha256 = artifact_sha256(bytes);
        let key = SigningKey::from_bytes(&[11u8; 32]);
        let (release, public_key) = sign_release(payload, &key).unwrap();
        verify_release_artifact(&release, &public_key, bytes).unwrap();
        verify_artifact_commitment(&release, bytes.len() as u64, &artifact_sha256(bytes)).unwrap();

        assert!(matches!(
            verify_artifact(&release, b"wrong size"),
            Err(ReleaseError::ArtifactSizeMismatch)
        ));
        assert!(matches!(
            verify_artifact(&release, b"test WASM"),
            Err(ReleaseError::ArtifactDigestMismatch)
        ));
        assert!(matches!(
            verify_artifact_commitment(&release, bytes.len() as u64, &"0".repeat(64)),
            Err(ReleaseError::ArtifactDigestMismatch)
        ));
    }
}
