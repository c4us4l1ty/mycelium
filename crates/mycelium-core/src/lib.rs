//! Shared protocol types and cryptographic release verification.
//!
//! This crate contains no application code and grants no host capabilities.

mod abi;
mod release;

pub use abi::*;
pub use release::{
    artifact_sha256, release_digest, sign_key_transition, sign_release, verify_artifact,
    verify_key_transition, verify_pinned_release, verify_pinned_release_artifact, verify_release,
    verify_release_artifact, AppIdentity, ArtifactDescriptor, CapabilityRequest,
    KeyTransitionPayload, PublisherPublicKey, PublisherTrustPin, ReleaseError, ReleasePayload,
    SignatureBlock, SignedKeyTransition, SignedRelease, HOST_ABI, KEY_TRANSITION_FORMAT,
    RELEASE_FORMAT, TRUST_PIN_FORMAT,
};
