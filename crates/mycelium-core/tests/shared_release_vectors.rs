use mycelium_core::{
    verify_pinned_release_artifact, PublisherPublicKey, PublisherTrustPin, SignedRelease,
};

const RELEASE: &str = include_str!("../../../tests/vectors/release-v0/release.json");
const PUBLISHER: &str = include_str!("../../../tests/vectors/release-v0/publisher.public.json");
const TRUST_PIN: &str = include_str!("../../../tests/vectors/release-v0/trust-pin.json");
const ARTIFACT: &[u8] = include_bytes!("../../../tests/vectors/release-v0/app.wasm");

#[test]
fn shared_release_vector_verifies_with_rust_core() {
    let release: SignedRelease = serde_json::from_str(RELEASE).unwrap();
    let publisher: PublisherPublicKey = serde_json::from_str(PUBLISHER).unwrap();
    let pin: PublisherTrustPin = serde_json::from_str(TRUST_PIN).unwrap();

    verify_pinned_release_artifact(&release, &pin, &publisher, ARTIFACT).unwrap();

    let mut tampered_release = release.clone();
    tampered_release.payload.app.name.push_str(" altered");
    assert!(verify_pinned_release_artifact(&tampered_release, &pin, &publisher, ARTIFACT).is_err());

    let mut tampered_artifact = ARTIFACT.to_vec();
    tampered_artifact[7] ^= 1;
    assert!(
        verify_pinned_release_artifact(&release, &pin, &publisher, &tampered_artifact).is_err()
    );

    let mut wrong_pin = pin;
    wrong_pin.app_id = "test.someone-else".into();
    assert!(verify_pinned_release_artifact(&release, &wrong_pin, &publisher, ARTIFACT).is_err());
}
