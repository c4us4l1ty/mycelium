const MAX_LOG_BYTES = 8192;
const MAX_UI_BYTES = 32768;
const MAX_FRAME_BYTES = 16 * 1024 * 1024;
const MAX_DIMENSION = 4096;
const decoder = new TextDecoder("utf-8", { fatal: true });
let instance;
let memory;
let eventExports = false;
let outputCount = 0;
let outputBytes = 0;

function resetOutputBudget() {
  outputCount = 0;
  outputBytes = 0;
}

function accountOutput(size) {
  outputCount += 1;
  outputBytes += size;
  if (outputCount > 64 || outputBytes > 64 * 1024) throw new Error("guest exceeded per-call host output budget");
}

function guestRange(pointer, length, maximum) {
  if (!Number.isInteger(pointer) || !Number.isInteger(length)) throw new Error("guest passed non-integer memory range arguments");
  const start = pointer >>> 0;
  const size = length >>> 0;
  const end = start + size;
  if (size > maximum || end > memory.buffer.byteLength || !Number.isSafeInteger(end)) throw new Error("guest memory range is invalid or exceeds host limits");
  return new Uint8Array(memory.buffer, start, size);
}

function checkModuleShape(module) {
  for (const item of WebAssembly.Module.imports(module)) {
    if (item.module !== "mycelium_host_v0" || item.kind !== "function" ||
        !["log", "ui_submit", "frame_submit"].includes(item.name)) {
      throw new Error(`unsupported Wasm import: ${item.module}.${item.name}`);
    }
  }
  const exports = new Map(WebAssembly.Module.exports(module).map((item) => [item.name, item.kind]));
  if (exports.get("memory") !== "memory") throw new Error("guest must export its linear memory");
  if (exports.get("mycelium_start") !== "function") throw new Error("guest must export mycelium_start");
  const eventNames = ["mycelium_event", "mycelium_alloc", "mycelium_dealloc"];
  const eventCount = eventNames.filter((name) => exports.has(name)).length;
  if (eventCount !== 0 && eventCount !== eventNames.length) throw new Error("guest has an incomplete event export group");
  for (const [name, kind] of exports) {
    if (["memory", "mycelium_start", "mycelium_event", "mycelium_alloc", "mycelium_dealloc"].includes(name)) {
      if ((name === "memory" && kind !== "memory") || (name !== "memory" && kind !== "function")) throw new Error(`invalid export kind for ${name}`);
    } else if (name === "mycelium_stop") {
      if (kind !== "function") throw new Error("mycelium_stop must be a function");
    } else if ((name === "__data_end" || name === "__heap_base") && kind === "global") {
      // Narrow Rust toolchain metadata exception also accepted by the native reference host.
    } else throw new Error(`unsupported Wasm export: ${name}`);
  }
  return eventCount === eventNames.length;
}

function importsForGuest() {
  return {
    mycelium_host_v0: {
      log(pointer, length) {
        const bytes = guestRange(pointer, length, MAX_LOG_BYTES);
        const text = decoder.decode(bytes);
        accountOutput(bytes.byteLength);
        postMessage({ type: "log", text });
      },
      ui_submit(pointer, length) {
        const bytes = guestRange(pointer, length, MAX_UI_BYTES);
        const json = decoder.decode(bytes);
        accountOutput(bytes.byteLength);
        postMessage({ type: "ui", json });
      },
      frame_submit(pointer, width, height, stride) {
        if (![pointer, width, height, stride].every(Number.isInteger)) throw new Error("guest frame arguments must be integers");
        const w = width >>> 0;
        const h = height >>> 0;
        const rowStride = stride >>> 0;
        if (w < 1 || h < 1 || w > MAX_DIMENSION || h > MAX_DIMENSION || rowStride < w * 4 ||
            rowStride > Math.floor(MAX_FRAME_BYTES / h)) {
          throw new Error("guest frame dimensions or stride exceed the browser-host limits");
        }
        const bytes = guestRange(pointer, rowStride * h, MAX_FRAME_BYTES).slice();
        accountOutput(bytes.byteLength);
        postMessage({ type: "frame", width: w, height: h, stride: rowStride, rgba: bytes.buffer }, [bytes.buffer]);
      },
    },
  };
}

async function initialize(bytes) {
  resetOutputBudget();
  const module = await WebAssembly.compile(bytes);
  eventExports = checkModuleShape(module);
  instance = await WebAssembly.instantiate(module, importsForGuest());
  memory = instance.exports.memory;
  if (!(memory instanceof WebAssembly.Memory)) throw new Error("guest memory export is invalid");
  const status = instance.exports.mycelium_start();
  if (!Number.isInteger(status)) throw new Error("mycelium_start returned a non-integer status");
  postMessage({ type: "started", status, events: eventExports });
}

function dispatchEvent(event) {
  if (!eventExports) throw new Error("guest does not support event delivery");
  if (!event || event.abi !== "mycelium.event.v0" || typeof event.type !== "string") throw new Error("invalid host event envelope");
  const json = new TextEncoder().encode(JSON.stringify(event));
  if (json.byteLength > 16 * 1024) throw new Error("event exceeds the ABI v0 size limit");
  resetOutputBudget();
  const pointerValue = instance.exports.mycelium_alloc(json.byteLength);
  if (!Number.isInteger(pointerValue)) throw new Error("guest allocator returned a non-integer pointer");
  const pointer = pointerValue >>> 0;
  if (pointer === 0) throw new Error("guest allocator rejected the event");
  const destination = guestRange(pointer, json.byteLength, 16 * 1024);
  destination.set(json);
  try {
    instance.exports.mycelium_event(pointer, json.byteLength);
  } finally {
    instance.exports.mycelium_dealloc(pointer, json.byteLength);
  }
  postMessage({ type: "event_done" });
}

self.onmessage = async (event) => {
  try {
    if (event.data?.type === "init") await initialize(event.data.bytes);
    else if (event.data?.type === "event") dispatchEvent(event.data.event);
    else throw new Error("unknown browser-host worker message");
  } catch (error) {
    postMessage({ type: "error", message: error?.message || "guest execution failed" });
  }
};
