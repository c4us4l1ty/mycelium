//! Shared protocol types and cryptographic release verification.
//!
//! This crate contains no application code and grants no host capabilities.

mod abi;
mod release;

pub use abi::*;
pub use release::{
    advance_trust_state, artifact_sha256, check_release_version, next_release_version_state,
    release_digest, sign_key_transition, sign_release, verify_artifact, verify_artifact_commitment,
    verify_key_transition, verify_pinned_release, verify_pinned_release_artifact, verify_release,
    verify_release_artifact, verify_trust_state_release, AppIdentity, ArtifactDescriptor,
    CapabilityRequest, KeyTransitionPayload, PublisherPublicKey, PublisherTrustPin,
    PublisherTrustState, ReleaseError, ReleasePayload, ReleaseVersionState, SignatureBlock,
    SignedKeyTransition, SignedRelease, HOST_ABI, KEY_TRANSITION_FORMAT,
    MAX_KEY_TRANSITION_SEQUENCE, RELEASE_FORMAT, RELEASE_VERSION_STATE_FORMAT, TRUST_PIN_FORMAT,
    TRUST_STATE_FORMAT,
};
