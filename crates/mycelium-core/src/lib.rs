//! Shared protocol types and cryptographic release verification.
//!
//! This crate contains no application code and grants no host capabilities.

mod abi;
mod release;

pub use abi::*;
pub use release::{
    artifact_sha256, release_digest, sign_release, verify_artifact, verify_pinned_release,
    verify_pinned_release_artifact, verify_release, verify_release_artifact, AppIdentity,
    ArtifactDescriptor, CapabilityRequest, PublisherPublicKey, PublisherTrustPin, ReleaseError,
    ReleasePayload, SignatureBlock, SignedRelease, HOST_ABI, RELEASE_FORMAT, TRUST_PIN_FORMAT,
};
