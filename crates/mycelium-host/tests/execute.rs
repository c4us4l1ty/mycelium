//! End-to-end contract tests for the isolated Wasm host executor.
//!
//! Every case feeds a hand-built `wasm32-unknown-unknown` module through
//! `execute_release*` against a release signed for the exact bytes, and
//! asserts the fail-closed error (or bounded output) the ABI v0 contract
//! requires. Module fixtures live in `wasm_consts.rs`.

#[path = "wasm_consts.rs"]
mod wasm_consts;

use wasm_consts::*;

use ed25519_dalek::SigningKey;
use mycelium_core::{
    artifact_sha256, sign_release, AppIdentity, ArtifactDescriptor, CapabilityRequest,
    PublisherPublicKey, PublisherTrustPin, PublisherTrustState, ReleasePayload, SignedRelease,
    HOST_ABI, RELEASE_FORMAT, TRUST_PIN_FORMAT, TRUST_STATE_FORMAT,
};
use mycelium_host::{
    execute_release, execute_release_with_events, start_pinned_session, start_trust_state_session,
    ExecutionError, ExecutionLimits, ExecutionOutput,
};

const VALID_EVENT: &str =
    r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"go"}"#;

/// Sign `wasm` as the `test.app` release and return the trusted key.
fn signed(wasm: &[u8]) -> (SignedRelease, PublisherPublicKey) {
    signed_with_capabilities(wasm, vec![])
}

fn signed_with_capabilities(
    wasm: &[u8],
    capabilities: Vec<CapabilityRequest>,
) -> (SignedRelease, PublisherPublicKey) {
    let payload = ReleasePayload {
        format: RELEASE_FORMAT.to_string(),
        app: AppIdentity {
            id: "test.app".to_string(),
            name: "T".to_string(),
            version: "0.1.0".to_string(),
        },
        abi: HOST_ABI.to_string(),
        target: "wasm32-unknown-unknown".to_string(),
        artifact: ArtifactDescriptor {
            path: "app.wasm".to_string(),
            media_type: "application/wasm".to_string(),
            size: wasm.len() as u64,
            sha256: artifact_sha256(wasm),
        },
        capabilities,
        origins: None,
    };
    sign_release(payload, &SigningKey::from_bytes(&[7u8; 32])).expect("sign release")
}

fn pin_for(release: &SignedRelease, key: &PublisherPublicKey) -> PublisherTrustPin {
    PublisherTrustPin {
        format: TRUST_PIN_FORMAT.into(),
        app_id: release.payload.app.id.clone(),
        key_id: key.key_id.clone(),
    }
}

fn run(wasm: &[u8]) -> Result<ExecutionOutput, ExecutionError> {
    let (release, key) = signed(wasm);
    execute_release(&release, &key, wasm)
}

fn run_with_events<'a, S: AsRef<str>>(
    wasm: &[u8],
    events: &[S],
) -> Result<ExecutionOutput, ExecutionError> {
    let (release, key) = signed(wasm);
    execute_release_with_events(&release, &key, wasm, ExecutionLimits::default(), events)
}

fn violation_of(result: Result<ExecutionOutput, ExecutionError>) -> String {
    match result {
        Err(ExecutionError::ImportViolation(message)) => message,
        other => panic!("expected ImportViolation, got {other:?}"),
    }
}

fn event_rejected_of(result: Result<ExecutionOutput, ExecutionError>) -> String {
    match result {
        Err(ExecutionError::EventRejected(message)) => message,
        other => panic!("expected EventRejected, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Start status
// ---------------------------------------------------------------------------

#[test]
fn nonzero_start_status_is_failure() {
    let err = run(STATUS42).expect_err("status 42 must fail");
    assert!(
        matches!(err, ExecutionError::StartFailed { status: 42 }),
        "{err:?}"
    );
}

#[test]
fn rust_sdk_framebuffer_fixture_runs_and_moves_through_the_reference_host() {
    let Some(path) = std::env::var_os("MYCELIUM_RUST_FIXTURE_WASM") else {
        eprintln!("skipping compiled Rust guest conformance fixture: CI build path is not set");
        return;
    };
    let wasm = std::fs::read(path).expect("read compiled Rust guest fixture");
    let (release, key) = signed(&wasm);
    let startup = execute_release(&release, &key, &wasm).expect("execute compiled Rust guest");
    assert_eq!(startup.status, 0);
    assert_eq!(startup.logs, vec!["Rust guest fixture started".to_string()]);
    assert_eq!(
        startup.ui.as_deref(),
        Some(
            r#"{"abi":"mycelium.ui.v0","title":"Rust SDK framebuffer fixture","elements":[{"type":"text","text":"Move the pixel with a move-right event"},{"type":"button","id":"move-right","label":"Move right"}]}"#
        )
    );
    let initial = startup
        .frame
        .expect("Rust fixture submits its initial frame");
    assert_eq!((initial.width, initial.height, initial.stride), (8, 8, 32));
    let initial_pixel = (4 * 8 + 3) * 4;
    assert_eq!(
        &initial.rgba[initial_pixel..initial_pixel + 4],
        &[24, 128, 220, 255]
    );

    let event = r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"move-right"}"#;
    let moved =
        execute_release_with_events(&release, &key, &wasm, ExecutionLimits::default(), &[event])
            .expect("deliver move-right event to Rust framebuffer guest");
    let frame = moved
        .frame
        .expect("Rust event handler submits updated frame");
    let moved_pixel = (4 * 8 + 4) * 4;
    assert_eq!(
        &frame.rgba[moved_pixel..moved_pixel + 4],
        &[24, 128, 220, 255]
    );
    assert_eq!(
        &frame.rgba[initial_pixel..initial_pixel + 4],
        &[0, 0, 0, 255]
    );
}

#[test]
fn cpp_framebuffer_guest_fixture_runs_ui_and_frame_through_the_reference_host() {
    let Some(path) = std::env::var_os("MYCELIUM_CPP_FIXTURE_WASM") else {
        eprintln!("skipping compiled C++ guest conformance fixture: CI build path is not set");
        return;
    };
    let wasm = std::fs::read(path).expect("read compiled C++ guest fixture");
    let (release, key) = signed(&wasm);
    let output = execute_release(&release, &key, &wasm).expect("execute compiled C++ guest");
    assert_eq!(output.status, 0);
    assert_eq!(
        output.logs,
        vec!["C++ framebuffer fixture started".to_string()]
    );
    assert_eq!(
        output.ui.as_deref(),
        Some(
            r#"{"abi":"mycelium.ui.v0","title":"C++ framebuffer fixture","elements":[{"type":"text","text":"Move the pixel with a move-right event"},{"type":"button","id":"move-right","label":"Move right"}]}"#
        )
    );
    let frame = output.frame.expect("C++ fixture submits one frame");
    assert_eq!((frame.width, frame.height, frame.stride), (8, 8, 32));
    let player = (4 * 8 + 3) * 4;
    assert_eq!(
        &frame.rgba[player..player + 4],
        &[24u8, 128u8, 220u8, 255u8]
    );
}

#[test]
fn cpp_framebuffer_guest_moves_in_response_to_host_events() {
    let Some(path) = std::env::var_os("MYCELIUM_CPP_FIXTURE_WASM") else {
        eprintln!("skipping compiled C++ framebuffer event fixture: CI build path is not set");
        return;
    };
    let wasm = std::fs::read(path).expect("read compiled C++ guest fixture");
    let (release, key) = signed(&wasm);
    let events = [
        r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"move-right"}"#,
        r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"move-right"}"#,
    ];
    let output =
        execute_release_with_events(&release, &key, &wasm, ExecutionLimits::default(), &events)
            .expect("deliver movement events to C++ framebuffer guest");
    let frame = output
        .frame
        .expect("event handler submits an updated frame");
    assert_eq!((frame.width, frame.height, frame.stride), (8, 8, 32));
    let player = (4 * 8 + 5) * 4;
    assert_eq!(
        &frame.rgba[player..player + 4],
        &[24u8, 128u8, 220u8, 255u8]
    );
    assert_eq!(
        &frame.rgba[(4 * 8 + 3) * 4..(4 * 8 + 3) * 4 + 4],
        &[0, 0, 0, 255]
    );
}

#[test]
fn c_sdk_framebuffer_fixture_runs_and_moves_through_the_reference_host() {
    let Some(path) = std::env::var_os("MYCELIUM_C_FIXTURE_WASM") else {
        eprintln!("skipping compiled C framebuffer conformance fixture: CI build path is not set");
        return;
    };
    let wasm = std::fs::read(path).expect("read compiled C guest fixture");
    let (release, key) = signed(&wasm);
    let startup = execute_release(&release, &key, &wasm).expect("execute compiled C guest");
    assert_eq!(startup.status, 0);
    assert_eq!(
        startup.logs,
        vec!["C framebuffer fixture started".to_string()]
    );
    assert_eq!(
        startup.ui.as_deref(),
        Some(
            r#"{"abi":"mycelium.ui.v0","title":"C framebuffer fixture","elements":[{"type":"text","text":"Move the pixel with a move-right event"},{"type":"button","id":"move-right","label":"Move right"}]}"#
        )
    );
    let initial = startup.frame.expect("C fixture submits its initial frame");
    assert_eq!((initial.width, initial.height, initial.stride), (8, 8, 32));
    let initial_pixel = (4 * 8 + 3) * 4;
    assert_eq!(
        &initial.rgba[initial_pixel..initial_pixel + 4],
        &[24, 128, 220, 255]
    );

    let event = r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"move-right"}"#;
    let moved =
        execute_release_with_events(&release, &key, &wasm, ExecutionLimits::default(), &[event])
            .expect("deliver move-right event to C framebuffer guest");
    let frame = moved.frame.expect("C event handler submits updated frame");
    let moved_pixel = (4 * 8 + 4) * 4;
    assert_eq!(
        &frame.rgba[moved_pixel..moved_pixel + 4],
        &[24, 128, 220, 255]
    );
    assert_eq!(
        &frame.rgba[initial_pixel..initial_pixel + 4],
        &[0, 0, 0, 255]
    );
}

#[test]
fn zero_start_status_succeeds() {
    let out = run(STATUS0).expect("status 0 must run");
    assert_eq!(out.status, 0);
    assert!(out.ui.is_none());
    assert!(out.frame.is_none());
}

#[test]
fn signed_but_unsupported_capabilities_fail_closed_before_execution() {
    let (release, key) = signed_with_capabilities(
        STATUS0,
        vec![
            CapabilityRequest::NetworkEgress {
                origins: vec!["https://api.example".into()],
            },
            CapabilityRequest::LocalStorage { quota_bytes: 4096 },
        ],
    );
    let expected = "network_egress, local_storage";

    for result in [
        execute_release(&release, &key, STATUS0).map(|_| ()),
        start_pinned_session(&release, &pin_for(&release, &key), &key, STATUS0).map(|_| ()),
        start_trust_state_session(
            &release,
            &PublisherTrustState {
                format: TRUST_STATE_FORMAT.into(),
                app_id: release.payload.app.id.clone(),
                key_id: key.key_id.clone(),
                sequence: 0,
            },
            &key,
            STATUS0,
        )
        .map(|_| ()),
    ] {
        match result {
            Err(ExecutionError::UnsupportedCapabilities { capabilities }) => {
                assert_eq!(capabilities, expected);
            }
            other => panic!("expected unsupported-capability rejection, got {other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Guest logging
// ---------------------------------------------------------------------------

#[test]
fn log_entries_are_collected() {
    let out = run(LOG_HELLO).expect("log hello");
    assert_eq!(out.logs, vec!["hello from guest".to_string()]);
}

#[test]
fn log_out_of_bounds_pointer_is_rejected() {
    let message = violation_of(run(LOG_OOB));
    assert!(
        message.contains("bounds") || message.contains("outside"),
        "{message}"
    );
}

#[test]
fn log_negative_pointer_is_rejected() {
    let message = violation_of(run(LOG_NEGATIVE));
    assert!(message.contains("negative"), "{message}");
}

#[test]
fn log_invalid_utf8_is_rejected() {
    let message = violation_of(run(LOG_BAD_UTF8));
    assert!(
        message.contains("UTF-8") || message.contains("utf"),
        "{message}"
    );
}

#[test]
fn log_over_budget_is_rejected() {
    // Two-page guest logging 40,000 bytes: in bounds, over MAX_LOG_BYTES.
    let message = violation_of(run(LOG_TOO_BIG));
    assert!(
        message.contains("8192") || message.contains("budget") || message.contains("exceeds"),
        "{message}"
    );
}

// ---------------------------------------------------------------------------
// Frame submission
// ---------------------------------------------------------------------------

#[test]
fn frame_with_too_small_stride_is_rejected() {
    let message = violation_of(run(FRAME_BAD_STRIDE));
    assert!(message.contains("stride"), "{message}");
}

#[test]
fn frame_over_total_budget_is_rejected() {
    // 4096x4096, stride 16384 = 64 MiB, far over the 4 MiB frame budget.
    let message = violation_of(run(FRAME_TOTAL_OVER_BUDGET));
    assert!(
        message.contains("byte limit") || message.contains("exceeds"),
        "{message}"
    );
}

#[test]
fn frame_negative_dimension_is_rejected() {
    let message = violation_of(run(FRAME_NEGATIVE));
    assert!(message.contains("positive"), "{message}");
}

#[test]
fn valid_frame_is_captured() {
    let out = run(FRAME_OK).expect("valid frame");
    let frame = out.frame.expect("frame captured");
    assert_eq!(frame.width, 2);
    assert_eq!(frame.height, 2);
    assert_eq!(frame.stride, 8);
    assert_eq!(frame.rgba.len(), 16);
}

// ---------------------------------------------------------------------------
// UI submission
// ---------------------------------------------------------------------------

#[test]
fn valid_ui_envelope_is_accepted() {
    let out = run(UI_OK).expect("ui ok");
    let ui = out.ui.expect("ui captured");
    assert_eq!(ui, r#"{"abi":"mycelium.ui.v0","title":"T","elements":[]}"#);
}

#[test]
fn ui_with_invalid_element_is_rejected() {
    let message = violation_of(run(UI_INVALID_ELEMENT));
    assert!(!message.is_empty());
}

#[test]
fn ui_with_duplicate_ids_is_rejected() {
    let message = violation_of(run(UI_DUPLICATE_IDS));
    assert!(
        message.contains("duplicate") || message.contains("id"),
        "{message}"
    );
}

#[test]
fn ui_with_wrong_abi_is_rejected() {
    let message = violation_of(run(UI_BAD_ABI));
    assert!(message.contains("abi"), "{message}");
}

#[test]
fn ui_over_budget_is_rejected() {
    let message = violation_of(run(UI_TOO_BIG));
    assert!(
        message.contains("16384") || message.contains("exceeds"),
        "{message}"
    );
}

// ---------------------------------------------------------------------------
// Module shape: start section, exports, imports
// ---------------------------------------------------------------------------

#[test]
fn module_level_start_section_is_rejected() {
    let err = run(WITH_START_SECTION).expect_err("start section");
    assert!(
        matches!(err, ExecutionError::UnexpectedStartSection),
        "{err:?}"
    );
}

#[test]
fn unknown_export_is_rejected() {
    let err = run(UNKNOWN_EXPORT).expect_err("extra export");
    match err {
        ExecutionError::UnknownExport { name } => assert_eq!(name, "helper"),
        other => panic!("expected UnknownExport, got {other:?}"),
    }
}

#[test]
fn missing_memory_definition_is_rejected() {
    let err = run(NO_MEMORY_EXPORT).expect_err("no memory");
    assert!(
        matches!(err, ExecutionError::InvalidMemoryCount(0)),
        "{err:?}"
    );
}

#[test]
fn missing_start_export_is_rejected() {
    let err = run(NO_START_EXPORT).expect_err("no start");
    match err {
        ExecutionError::MissingExport { name } => assert_eq!(name, "mycelium_start"),
        other => panic!("expected MissingExport, got {other:?}"),
    }
}

#[test]
fn start_export_with_wrong_signature_is_rejected() {
    let err = run(START_WRONG_SIGNATURE).expect_err("bad start sig");
    match err {
        ExecutionError::ExportSignatureMismatch { name } => assert_eq!(name, "mycelium_start"),
        other => panic!("expected ExportSignatureMismatch, got {other:?}"),
    }
}

#[test]
fn wasi_import_is_rejected() {
    let err = run(IMPORT_WASI).expect_err("wasi");
    match err {
        ExecutionError::UnknownImport { module, name } => {
            assert_eq!(module, "wasi_snapshot_preview1");
            assert_eq!(name, "proc_exit");
        }
        other => panic!("expected UnknownImport, got {other:?}"),
    }
}

#[test]
fn unknown_host_import_name_is_rejected() {
    let err = run(IMPORT_UNKNOWN_HOST_FN).expect_err("unknown fn");
    match err {
        ExecutionError::UnknownImport { module, name } => {
            assert_eq!(module, "mycelium_host_v0");
            assert_eq!(name, "not_a_real_import");
        }
        other => panic!("expected UnknownImport, got {other:?}"),
    }
}

#[test]
fn foreign_module_import_is_rejected() {
    let err = run(IMPORT_FOREIGN_MODULE).expect_err("env import");
    match err {
        ExecutionError::UnknownImport { module, .. } => assert_eq!(module, "env"),
        other => panic!("expected UnknownImport, got {other:?}"),
    }
}

#[test]
fn log_import_with_wrong_signature_is_rejected() {
    let err = run(IMPORT_LOG_WRONG_SIGNATURE).expect_err("bad log sig");
    match err {
        ExecutionError::ImportSignatureMismatch { name } => assert_eq!(name, "log"),
        other => panic!("expected ImportSignatureMismatch, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Runtime behaviour: traps and fuel
// ---------------------------------------------------------------------------

#[test]
fn guest_unreachable_traps() {
    let err = run(GUEST_UNREACHABLE).expect_err("unreachable");
    assert!(matches!(err, ExecutionError::Trap(_)), "{err:?}");
}

#[test]
fn infinite_loop_exhausts_fuel_not_time() {
    let err = run(INFINITE_LOOP).expect_err("loop");
    assert!(matches!(err, ExecutionError::FuelExhausted), "{err:?}");
}

#[test]
fn memory_over_budget_is_rejected_at_instantiation() {
    // Two-page memory with the default 64 MiB budget still fits; the
    // fixture declares a memory the store limiter refuses outright.
    let err = run(MEMORY_OVER_BUDGET).expect_err("big memory");
    assert!(matches!(err, ExecutionError::Instantiation(_)), "{err:?}");
}

#[test]
fn optional_stop_export_with_correct_signature_is_accepted() {
    let out = run(STOP_EXPORT).expect("stop export");
    assert_eq!(out.status, 0);
}

// ---------------------------------------------------------------------------
// Pinned, live guest sessions
// ---------------------------------------------------------------------------

#[test]
fn pinned_session_keeps_guest_live_across_multiple_events() {
    let (release, key) = signed(EVENT_GROUP_FULL);
    let pin = pin_for(&release, &key);
    let mut session =
        start_pinned_session(&release, &pin, &key, EVENT_GROUP_FULL).expect("trusted guest starts");

    assert!(session.is_running());
    session.dispatch_event(VALID_EVENT).expect("first event");
    session.dispatch_event(VALID_EVENT).expect("second event");

    let output = session.output();
    assert_eq!(output.logs, vec![VALID_EVENT, VALID_EVENT]);
    assert!(output.fuel_consumed > 0);
    session.stop().expect("session stops");
    assert!(!session.is_running());
}

#[test]
fn pinned_session_rejects_wrong_app_pin_before_execution() {
    let (release, key) = signed(STATUS0);
    let mut pin = pin_for(&release, &key);
    pin.app_id = "other.app".into();

    let err = start_pinned_session(&release, &pin, &key, STATUS0)
        .err()
        .expect("wrong app pin rejected");
    assert!(matches!(err, ExecutionError::Release(_)), "{err:?}");
}

#[test]
fn pinned_session_rejects_tampered_artifact_before_module_parsing() {
    let (release, key) = signed(STATUS0);
    let pin = pin_for(&release, &key);
    let mut tampered = STATUS0.to_vec();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;

    let err = start_pinned_session(&release, &pin, &key, &tampered)
        .err()
        .expect("tampered artifact rejected");
    assert!(matches!(err, ExecutionError::Release(_)), "{err:?}");
}

#[test]
fn pinned_session_rejects_signed_invalid_wasm_module() {
    let invalid_wasm = b"not a WebAssembly module";
    let (release, key) = signed(invalid_wasm);
    let pin = pin_for(&release, &key);

    let err = start_pinned_session(&release, &pin, &key, invalid_wasm)
        .err()
        .expect("invalid module rejected");
    assert!(matches!(err, ExecutionError::InvalidModule(_)), "{err:?}");
}

#[test]
fn trust_state_session_accepts_active_key_and_app() {
    let (release, key) = signed(STATUS0);
    let state = PublisherTrustState::from_pin(&pin_for(&release, &key)).unwrap();

    let session = start_trust_state_session(&release, &state, &key, STATUS0)
        .expect("active trust state permits launch");
    assert!(session.is_running());
}

#[test]
fn trust_state_session_rejects_wrong_app_before_execution() {
    let (release, key) = signed(STATUS0);
    let mut state = PublisherTrustState::from_pin(&pin_for(&release, &key)).unwrap();
    state.app_id = "other.app".into();

    let err = start_trust_state_session(&release, &state, &key, STATUS0)
        .err()
        .expect("wrong trust-state app rejected");
    assert!(matches!(err, ExecutionError::Release(_)), "{err:?}");
}

// ---------------------------------------------------------------------------
// Event delivery
// ---------------------------------------------------------------------------

#[test]
fn valid_button_event_is_delivered_and_echoed() {
    let out = run_with_events(EVENT_GROUP_FULL, &[VALID_EVENT]).expect("event ok");
    assert_eq!(out.status, 0);
    assert_eq!(out.logs.last().map(String::as_str), Some(VALID_EVENT));
}

#[test]
fn events_without_delivery_group_are_unavailable() {
    let err = run_with_events(STATUS0, &[VALID_EVENT]).expect_err("no event group");
    assert!(
        matches!(err, ExecutionError::EventDeliveryUnavailable),
        "{err:?}"
    );
}

#[test]
fn partial_event_group_is_rejected() {
    let err = run(EVENT_GROUP_PARTIAL).expect_err("partial group");
    assert!(
        matches!(err, ExecutionError::IncompleteEventExports),
        "{err:?}"
    );
}

#[test]
fn event_targeting_stale_id_is_rejected() {
    let stale = r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"nope"}"#;
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &[stale]));
    assert!(
        message.contains("nope") || message.contains("target"),
        "{message}"
    );
}

#[test]
fn event_type_mismatched_with_control_is_rejected() {
    let wrong = r#"{"abi":"mycelium.event.v0","type":"input_change","target_id":"go","value":"x"}"#;
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &[wrong]));
    assert!(!message.is_empty());
}

#[test]
fn schema_invalid_event_is_rejected() {
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &[r#"{"type":"nope"}"#]));
    assert!(!message.is_empty());
}

#[test]
fn oversized_event_is_rejected() {
    let mut padded =
        String::from(r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"go"} "#);
    while padded.len() <= 16 * 1024 {
        padded.push(' ');
    }
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &[padded.as_str()]));
    assert!(
        message.contains("16384") || message.contains("exceeds"),
        "{message}"
    );
}

#[test]
fn event_with_unknown_field_is_rejected() {
    let extra =
        r#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"go","extra":true}"#;
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &[extra]));
    assert!(!message.is_empty());
}

#[test]
fn event_count_over_budget_is_rejected() {
    let events = vec![VALID_EVENT; 65];
    let message = event_rejected_of(run_with_events(EVENT_GROUP_FULL, &events));
    assert!(
        message.contains("65") || message.contains("budget"),
        "{message}"
    );
}

// ---------------------------------------------------------------------------
// Verification happens before anything else
// ---------------------------------------------------------------------------

#[test]
fn tampered_artifact_fails_verification() {
    let mut wasm = STATUS0.to_vec();
    // Flip one byte inside the start function body (last byte is `end`).
    let last = wasm.len() - 1;
    wasm[last] ^= 0x01;
    let (release, key) = signed(STATUS0);
    let err = execute_release(&release, &key, &wasm).expect_err("tampered");
    assert!(matches!(err, ExecutionError::Release(_)), "{err:?}");
}
