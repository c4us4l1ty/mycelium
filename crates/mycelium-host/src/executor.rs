//! Module shape enforcement, instantiation, `mycelium_start` invocation,
//! and bounded event delivery.
//!
//! Pipeline: artifact verification (in [`crate::execute_inner`]) →
//! structural scan (start section, exactly one defined memory) →
//! compilation under strict engine limits → exact import/export contract
//! checks → store with fuel + resource limits → instantiate → invoke
//! `mycelium_start` → deliver events through the complete event-delivery
//! group → collect bounded output.
//!
//! Guest data (logs, UI JSON, frames, event payloads) is untrusted. It
//! is validated and copied as data only; nothing here renders it or
//! treats it as HTML.

use mycelium_core::{
    verify_release_artifact, PublisherPublicKey, SignedRelease, EXPORT_ALLOC, EXPORT_DEALLOC,
    EXPORT_EVENT, EXPORT_MEMORY, EXPORT_START, EXPORT_STOP, HOST_IMPORT_MODULE, IMPORT_FRAME_SUBMIT,
    IMPORT_LOG, IMPORT_UI_SUBMIT,
};
use wasmi::{
    core::{TrapCode, ValType},
    Config, Engine, EnforcedLimits, Extern, ExternType, FuncType, Linker, Module, Store,
};
use wasmparser::{Parser, Payload};

use crate::error::ExecutionError;
use crate::limits::ExecutionLimits;
use crate::output::ExecutionOutput;
use crate::schema;
use crate::state::{host_frame_submit, host_log, host_ui_submit, GuestViolation, HostState};

/// Structural scan that runs before compilation: rejects any module-level
/// start section and requires exactly one defined linear memory.
fn scan_module_shape(wasm: &[u8]) -> Result<(), ExecutionError> {
    let mut memory_count = 0usize;
    for payload in Parser::new(0).parse_all(wasm) {
        match payload.map_err(|error| ExecutionError::InvalidModule(error.to_string()))? {
            Payload::StartSection { .. } => {
                return Err(ExecutionError::UnexpectedStartSection);
            }
            Payload::MemorySection(reader) => {
                for memory in reader.into_iter() {
                    memory.map_err(|error| ExecutionError::InvalidModule(error.to_string()))?;
                    memory_count += 1;
                }
            }
            _ => {}
        }
    }
    if memory_count != 1 {
        return Err(ExecutionError::InvalidMemoryCount(memory_count));
    }
    Ok(())
}

fn sig_is(ft: &FuncType, params: &[ValType], results: &[ValType]) -> bool {
    ft.params() == params && ft.results() == results
}

/// The module may import nothing, or exactly the three ABI v0 host
/// functions with their exact signatures — nothing else.
fn check_imports(module: &Module) -> Result<(), ExecutionError> {
    for import in module.imports() {
        let (found_module, name) = (import.module(), import.name());
        if found_module != HOST_IMPORT_MODULE {
            return Err(ExecutionError::UnknownImport {
                module: found_module.into(),
                name: name.into(),
            });
        }
        let ExternType::Func(func_type) = import.ty() else {
            return Err(ExecutionError::ImportSignatureMismatch {
                name: name.into(),
            });
        };
        let expected_params: &[ValType] = match name {
            IMPORT_LOG | IMPORT_UI_SUBMIT => &[ValType::I32, ValType::I32],
            IMPORT_FRAME_SUBMIT => &[ValType::I32, ValType::I32, ValType::I32, ValType::I32],
            _ => {
                return Err(ExecutionError::UnknownImport {
                    module: found_module.into(),
                    name: name.into(),
                });
            }
        };
        if !sig_is(func_type, expected_params, &[]) {
            return Err(ExecutionError::ImportSignatureMismatch {
                name: name.into(),
            });
        }
    }
    Ok(())
}

/// The module must export exactly the ABI v0 export set with exact
/// signatures: one `memory`, `mycelium_start`, the all-or-none
/// event-delivery group, and optional `mycelium_stop`. Returns whether
/// the complete event-delivery group is present.
fn check_exports(module: &Module) -> Result<bool, ExecutionError> {
    let mut has_memory = false;
    let mut has_start = false;
    let mut event_group = 0u8;
    for export in module.exports() {
        let name = export.name();
        match name {
            EXPORT_MEMORY => {
                has_memory = true;
                if !matches!(export.ty(), ExternType::Memory(_)) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_MEMORY,
                    });
                }
            }
            EXPORT_START => {
                has_start = true;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_START,
                    });
                };
                if !sig_is(func_type, &[], &[ValType::I32]) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_START,
                    });
                }
            }
            EXPORT_EVENT => {
                event_group += 1;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_EVENT,
                    });
                };
                if !sig_is(func_type, &[ValType::I32, ValType::I32], &[]) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_EVENT,
                    });
                }
            }
            EXPORT_ALLOC => {
                event_group += 1;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_ALLOC,
                    });
                };
                if !sig_is(func_type, &[ValType::I32], &[ValType::I32]) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_ALLOC,
                    });
                }
            }
            EXPORT_DEALLOC => {
                event_group += 1;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_DEALLOC,
                    });
                };
                if !sig_is(func_type, &[ValType::I32, ValType::I32], &[]) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_DEALLOC,
                    });
                }
            }
            EXPORT_STOP => {
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_STOP,
                    });
                };
                if !sig_is(func_type, &[], &[]) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: EXPORT_STOP,
                    });
                }
            }
            other => {
                return Err(ExecutionError::UnknownExport {
                    name: other.into(),
                });
            }
        }
    }
    if !has_memory {
        return Err(ExecutionError::MissingExport { name: EXPORT_MEMORY });
    }
    if !has_start {
        return Err(ExecutionError::MissingExport { name: EXPORT_START });
    }
    if event_group != 0 && event_group != 3 {
        return Err(ExecutionError::IncompleteEventExports);
    }
    Ok(event_group == 3)
}

/// Map a runtime error from invoking guest code onto the host error
/// vocabulary: host-rule violations, fuel exhaustion, or guest traps.
fn map_runtime_error(error: wasmi::Error) -> ExecutionError {
    if let Some(violation) = error.downcast_ref::<GuestViolation>() {
        return ExecutionError::ImportViolation(violation.0.clone());
    }
    if error.as_trap_code() == Some(TrapCode::OutOfFuel) {
        return ExecutionError::FuelExhausted;
    }
    ExecutionError::Trap(error.to_string())
}

fn expect_func(
    store: &wasmi::Store<HostState>,
    instance: &wasmi::Instance,
    name: &'static str,
) -> Result<wasmi::Func, ExecutionError> {
    match instance.get_export(store, name) {
        Some(Extern::Func(func)) => Ok(func),
        _ => Err(ExecutionError::MissingExport { name }),
    }
}

fn expect_memory(
    store: &wasmi::Store<HostState>,
    instance: &wasmi::Instance,
) -> Result<wasmi::Memory, ExecutionError> {
    match instance.get_export(store, EXPORT_MEMORY) {
        Some(Extern::Memory(memory)) => Ok(memory),
        _ => Err(ExecutionError::MissingExport { name: EXPORT_MEMORY }),
    }
}

/// Execute a verified release: enforce the ABI v0 contract, run
/// `mycelium_start`, deliver `events` (when given), and collect bounded
/// output.
///
/// The artifact is verified against `trusted_key` before anything else
/// touches the bytes. A nonzero `mycelium_start` status discards all UI
/// and frame output and dispatches no events.
pub(crate) fn execute_inner(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
    limits: ExecutionLimits,
    events: &[&str],
) -> Result<ExecutionOutput, ExecutionError> {
    // 1. Cryptographic verification first: no parsing of unverified bytes.
    verify_release_artifact(release, trusted_key, wasm)?;

    // 2. Structural scan before compilation.
    scan_module_shape(wasm)?;

    // 3. Engine: strict enforced limits + fuel metering (an instruction
    //    budget, never a wall-clock deadline).
    let mut config = Config::default();
    config.consume_fuel(true);
    config.enforced_limits(EnforcedLimits::strict());
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm)
        .map_err(|error| ExecutionError::InvalidModule(error.to_string()))?;

    // 4. Exact import/export contract.
    check_imports(&module)?;
    let has_event_group = check_exports(&module)?;

    // 5. Event preconditions (cheap checks before any instantiation).
    if events.len() > limits.max_events {
        return Err(ExecutionError::EventRejected(format!(
            "{} events exceed the {} event budget",
            events.len(),
            limits.max_events
        )));
    }
    if !events.is_empty() && !has_event_group {
        return Err(ExecutionError::EventDeliveryUnavailable);
    }

    // 6. Store, linker, instantiation. The module-level start section was
    //    rejected above, so `start()` performs no guest code beyond
    //    instance initialization (memory pre-sizing goes through the
    //    store limiter).
    let state = HostState::new(limits.clone());
    let mut store = Store::new(&engine, state);
    store
        .set_fuel(limits.max_fuel)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    store.limiter(|state| &mut state.store_limits);

    let mut linker: Linker<HostState> = Linker::new(&engine);
    linker
        .func_wrap(HOST_IMPORT_MODULE, IMPORT_LOG, host_log)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    linker
        .func_wrap(HOST_IMPORT_MODULE, IMPORT_UI_SUBMIT, host_ui_submit)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    linker
        .func_wrap(HOST_IMPORT_MODULE, IMPORT_FRAME_SUBMIT, host_frame_submit)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;

    let instance_pre = linker
        .instantiate(&mut store, &module)
        .map_err(|error| ExecutionError::Instantiation(error.to_string()))?;
    let instance = instance_pre
        .start(&mut store)
        .map_err(|error| ExecutionError::Instantiation(error.to_string()))?;

    // 7. Invoke `mycelium_start`; nonzero status discards everything.
    let start = expect_func(&store, &instance, EXPORT_START)?;
    let start = start
        .typed::<(), i32>(&store)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    let status = start.call(&mut store, ()).map_err(map_runtime_error)?;
    if status != 0 {
        // Any UI/frame submitted before the failure is dropped with this
        // error; no events are dispatched.
        return Err(ExecutionError::StartFailed { status });
    }

    // 8. Deliver events through the complete event-delivery group:
    //    validate → mycelium_alloc → bounds-checked write →
    //    mycelium_event → mycelium_dealloc.
    if !events.is_empty() {
        let memory = expect_memory(&store, &instance)?;
        let alloc = expect_func(&store, &instance, EXPORT_ALLOC)?
            .typed::<(i32,), i32>(&store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;
        let event = expect_func(&store, &instance, EXPORT_EVENT)?
            .typed::<(i32, i32), ()>(&store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;
        let dealloc = expect_func(&store, &instance, EXPORT_DEALLOC)?
            .typed::<(i32, i32), ()>(&store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;

        for event_json in events {
            // Size cap + schema + target vetting against the *current*
            // UI (the guest may have replaced it during earlier events).
            {
                let controls = &store.data().controls;
                schema::parse_and_validate_event(event_json, controls)
                    .map_err(ExecutionError::EventRejected)?;
            }
            let len = i32::try_from(event_json.len()).map_err(|_| {
                ExecutionError::EventRejected("event does not fit guest address space".into())
            })?;
            let ptr = alloc.call(&mut store, (len,)).map_err(map_runtime_error)?;
            // Bounds-checked write into guest memory.
            {
                let data = memory.data_mut(&mut store);
                let start = usize::try_from(ptr).map_err(|_| {
                    ExecutionError::EventRejected(
                        "mycelium_alloc returned a negative pointer".into(),
                    )
                })?;
                let end = start.checked_add(event_json.len()).ok_or_else(|| {
                    ExecutionError::EventRejected("allocation range overflows".into())
                })?;
                let slot = data.get_mut(start..end).ok_or_else(|| {
                    ExecutionError::EventRejected(
                        "mycelium_alloc returned an out-of-bounds pointer".into(),
                    )
                })?;
                slot.copy_from_slice(event_json.as_bytes());
            }
            event
                .call(&mut store, (ptr, len))
                .map_err(map_runtime_error)?;
            dealloc
                .call(&mut store, (ptr, len))
                .map_err(map_runtime_error)?;
        }
    }

    // 9. Collect bounded output.
    let fuel_consumed = limits
        .max_fuel
        .checked_sub(store.get_fuel().map_err(|error| ExecutionError::Setup(error.to_string()))?)
        .unwrap_or(limits.max_fuel);
    let state = store.into_data();
    Ok(ExecutionOutput {
        status: 0,
        logs: state.logs,
        ui: state.ui,
        frame: state.frame,
        fuel_consumed,
    })
}
