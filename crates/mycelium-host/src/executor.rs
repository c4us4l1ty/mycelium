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
    EXPORT_EVENT, EXPORT_MEMORY, EXPORT_START, EXPORT_STOP, HOST_IMPORT_MODULE,
    IMPORT_FRAME_SUBMIT, IMPORT_LOG, IMPORT_UI_SUBMIT,
};
use wasmi::{
    core::{TrapCode, ValType},
    Config, EnforcedLimits, Engine, Extern, ExternType, Func, FuncType, Linker, Memory, Module,
    Store,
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
            return Err(ExecutionError::ImportSignatureMismatch { name: name.into() });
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
            return Err(ExecutionError::ImportSignatureMismatch { name: name.into() });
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
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_START });
                };
                if !sig_is(func_type, &[], &[ValType::I32]) {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_START });
                }
            }
            EXPORT_EVENT => {
                event_group += 1;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_EVENT });
                };
                if !sig_is(func_type, &[ValType::I32, ValType::I32], &[]) {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_EVENT });
                }
            }
            EXPORT_ALLOC => {
                event_group += 1;
                let ExternType::Func(func_type) = export.ty() else {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_ALLOC });
                };
                if !sig_is(func_type, &[ValType::I32], &[ValType::I32]) {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_ALLOC });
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
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_STOP });
                };
                if !sig_is(func_type, &[], &[]) {
                    return Err(ExecutionError::ExportSignatureMismatch { name: EXPORT_STOP });
                }
            }
            "__data_end" | "__heap_base" => {
                if !matches!(export.ty(), ExternType::Global(_)) {
                    return Err(ExecutionError::ExportSignatureMismatch {
                        name: "Rust toolchain metadata global",
                    });
                }
            }
            other => {
                return Err(ExecutionError::UnknownExport { name: other.into() });
            }
        }
    }
    if !has_memory {
        return Err(ExecutionError::MissingExport {
            name: EXPORT_MEMORY,
        });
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
        _ => Err(ExecutionError::MissingExport {
            name: EXPORT_MEMORY,
        }),
    }
}

/// A live Wasmi instance for one verified guest.
///
/// Each guest entrypoint receives a fresh instruction budget. The host
/// application must additionally apply an event-rate policy appropriate
/// to its UI loop.
pub struct GuestSession {
    store: Store<HostState>,
    memory: Memory,
    event_functions: Option<(Func, Func, Func)>,
    stop: Option<Func>,
    limits: ExecutionLimits,
    fuel_consumed: u64,
    running: bool,
}

impl GuestSession {
    /// Validate and dispatch one UTF-8 JSON event to the live guest.
    ///
    /// The configured fuel budget applies to this guest entrypoint call.
    /// The caller is responsible for enforcing any session-wide event-rate
    /// policy. A guest trap or allocator failure stops the session.
    pub fn dispatch_event(&mut self, event_json: &str) -> Result<ExecutionOutput, ExecutionError> {
        if !self.running {
            return Err(ExecutionError::Setup("guest session is stopped".into()));
        }
        let Some((alloc, event, dealloc)) = self.event_functions.clone() else {
            return Err(ExecutionError::EventDeliveryUnavailable);
        };
        if self.limits.max_events == 0 {
            return Err(ExecutionError::EventRejected("event budget is zero".into()));
        }
        schema::parse_and_validate_event(event_json, &self.store.data().controls)
            .map_err(ExecutionError::EventRejected)?;
        let len = i32::try_from(event_json.len()).map_err(|_| {
            ExecutionError::EventRejected("event does not fit guest address space".into())
        })?;
        self.store
            .set_fuel(self.limits.max_fuel)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;

        let result = self.dispatch_event_inner(alloc, event, dealloc, event_json, len);
        if result.is_err() {
            // Guest execution or allocator failure leaves session state
            // uncertain; do not dispatch further input to this instance.
            self.running = false;
        }
        result?;
        self.record_fuel()?;
        Ok(self.output())
    }

    fn dispatch_event_inner(
        &mut self,
        alloc: Func,
        event: Func,
        dealloc: Func,
        event_json: &str,
        len: i32,
    ) -> Result<(), ExecutionError> {
        let alloc = alloc
            .typed::<(i32,), i32>(&self.store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;
        let ptr = alloc
            .call(&mut self.store, (len,))
            .map_err(map_runtime_error)?;
        let start = usize::try_from(ptr).map_err(|_| {
            ExecutionError::EventRejected("mycelium_alloc returned a negative pointer".into())
        })?;
        let end = start
            .checked_add(event_json.len())
            .ok_or_else(|| ExecutionError::EventRejected("allocation range overflows".into()))?;
        let slot = self
            .memory
            .data_mut(&mut self.store)
            .get_mut(start..end)
            .ok_or_else(|| {
                ExecutionError::EventRejected(
                    "mycelium_alloc returned an out-of-bounds pointer".into(),
                )
            })?;
        slot.copy_from_slice(event_json.as_bytes());

        event
            .typed::<(i32, i32), ()>(&self.store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?
            .call(&mut self.store, (ptr, len))
            .map_err(map_runtime_error)?;
        dealloc
            .typed::<(i32, i32), ()>(&self.store)
            .map_err(|error| ExecutionError::Setup(error.to_string()))?
            .call(&mut self.store, (ptr, len))
            .map_err(map_runtime_error)
    }

    /// Return a snapshot of the latest bounded guest output.
    ///
    /// UI JSON and frame bytes remain untrusted data; this method does not
    /// render them.
    pub fn output(&self) -> ExecutionOutput {
        let state = self.store.data();
        ExecutionOutput {
            status: 0,
            logs: state.logs.clone(),
            ui: state.ui.clone(),
            frame: state.frame.clone(),
            fuel_consumed: self.fuel_consumed,
        }
    }

    /// Whether this guest instance may still receive events.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Stop the session and invoke the optional guest stop export once.
    pub fn stop(&mut self) -> Result<ExecutionOutput, ExecutionError> {
        if !self.running {
            return Ok(self.output());
        }
        self.running = false;
        if let Some(stop) = self.stop.clone() {
            self.store
                .set_fuel(self.limits.max_fuel)
                .map_err(|error| ExecutionError::Setup(error.to_string()))?;
            stop.typed::<(), ()>(&self.store)
                .map_err(|error| ExecutionError::Setup(error.to_string()))?
                .call(&mut self.store, ())
                .map_err(map_runtime_error)?;
            self.record_fuel()?;
        }
        Ok(self.output())
    }

    fn record_fuel(&mut self) -> Result<(), ExecutionError> {
        let remaining = self
            .store
            .get_fuel()
            .map_err(|error| ExecutionError::Setup(error.to_string()))?;
        self.fuel_consumed = self
            .fuel_consumed
            .saturating_add(self.limits.max_fuel.saturating_sub(remaining));
        Ok(())
    }
}

/// Execute a verified release once, optionally delivering a bounded batch
/// of events before collecting output.
pub(crate) fn execute_inner(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
    limits: ExecutionLimits,
    events: &[&str],
) -> Result<ExecutionOutput, ExecutionError> {
    verify_release_artifact(release, trusted_key, wasm)?;
    super::ensure_supported_capabilities(release)?;
    let mut session = start_verified_inner(wasm, limits, Some(events))?;
    for event_json in events {
        session.dispatch_event(event_json)?;
    }
    Ok(session.output())
}

/// Create a live guest instance after the caller has verified the release
/// and artifact against an independently trusted key and, where required,
/// an app-specific pin.
pub(crate) fn start_verified_inner(
    wasm: &[u8],
    limits: ExecutionLimits,
    initial_events: Option<&[&str]>,
) -> Result<GuestSession, ExecutionError> {
    scan_module_shape(wasm)?;

    let mut config = Config::default();
    config.consume_fuel(true);
    config.enforced_limits(EnforcedLimits::strict());
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm)
        .map_err(|error| ExecutionError::InvalidModule(error.to_string()))?;
    check_imports(&module)?;
    let has_event_group = check_exports(&module)?;

    if let Some(events) = initial_events {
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
    }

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

    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(|error| ExecutionError::Instantiation(error.to_string()))?
        .start(&mut store)
        .map_err(|error| ExecutionError::Instantiation(error.to_string()))?;

    let start = expect_func(&store, &instance, EXPORT_START)?
        .typed::<(), i32>(&store)
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    let status = start.call(&mut store, ()).map_err(map_runtime_error)?;
    let remaining = store
        .get_fuel()
        .map_err(|error| ExecutionError::Setup(error.to_string()))?;
    let fuel_consumed = limits.max_fuel.saturating_sub(remaining);
    if status != 0 {
        return Err(ExecutionError::StartFailed { status });
    }

    let memory = expect_memory(&store, &instance)?;
    let event_functions = if has_event_group {
        Some((
            expect_func(&store, &instance, EXPORT_ALLOC)?,
            expect_func(&store, &instance, EXPORT_EVENT)?,
            expect_func(&store, &instance, EXPORT_DEALLOC)?,
        ))
    } else {
        None
    };
    let stop = match instance.get_export(&store, EXPORT_STOP) {
        Some(Extern::Func(func)) => Some(func),
        _ => None,
    };

    Ok(GuestSession {
        store,
        memory,
        event_functions,
        stop,
        limits,
        fuel_consumed,
        running: true,
    })
}
