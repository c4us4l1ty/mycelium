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

class WasmReader {
  constructor(bytes) { this.bytes = bytes; this.offset = 0; }
  get remaining() { return this.bytes.length - this.offset; }
  readByte() {
    if (this.offset >= this.bytes.length) throw new Error("truncated Wasm section");
    return this.bytes[this.offset++];
  }
  readU32() {
    let result = 0;
    let shift = 0;
    for (let index = 0; index < 5; index += 1) {
      const byte = this.readByte();
      if (index === 4 && (byte & 0xf0) !== 0) throw new Error("invalid Wasm unsigned integer");
      result += (byte & 0x7f) * (2 ** shift);
      if ((byte & 0x80) === 0) return result;
      shift += 7;
    }
    throw new Error("invalid Wasm unsigned integer");
  }
  readBytes(length) {
    if (!Number.isSafeInteger(length) || length < 0 || length > this.remaining) throw new Error("Wasm section is truncated");
    const bytes = this.bytes.subarray(this.offset, this.offset + length);
    this.offset += length;
    return bytes;
  }
  readName() {
    const length = this.readU32();
    if (length > 1024) throw new Error("Wasm import/export name exceeds the parser limit");
    return decoder.decode(this.readBytes(length));
  }
  readCount(maximum, label) {
    const count = this.readU32();
    if (count > maximum) throw new Error(`${label} exceeds the browser-host parser limit`);
    return count;
  }
}

function readValueType(reader) {
  const code = reader.readByte();
  const names = new Map([[0x7f, "i32"], [0x7e, "i64"], [0x7d, "f32"], [0x7c, "f64"], [0x7b, "v128"], [0x70, "funcref"], [0x6f, "externref"]]);
  const name = names.get(code);
  if (!name) throw new Error("unsupported Wasm value type in the browser host");
  return name;
}

function readFunctionType(reader) {
  if (reader.readByte() !== 0x60) throw new Error("unsupported Wasm type declaration in the browser host");
  const parameterCount = reader.readCount(64, "Wasm function parameters");
  const parameters = [];
  for (let i = 0; i < parameterCount; i += 1) parameters.push(readValueType(reader));
  const resultCount = reader.readCount(4, "Wasm function results");
  const results = [];
  for (let i = 0; i < resultCount; i += 1) results.push(readValueType(reader));
  return { parameters, results };
}

function sameSignature(actual, parameters, results) {
  return actual && actual.parameters.length === parameters.length && actual.results.length === results.length &&
    actual.parameters.every((item, index) => item === parameters[index]) &&
    actual.results.every((item, index) => item === results[index]);
}

function checkModuleShape(bytes) {
  const wasm = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (wasm.length < 8 || wasm[0] !== 0 || wasm[1] !== 0x61 || wasm[2] !== 0x73 || wasm[3] !== 0x6d) {
    throw new Error("artifact is not a Wasm module");
  }
  const types = [];
  const importedFunctions = [];
  const definedFunctions = [];
  const exports = new Map();
  let memoryLimits = null;
  let offset = 8;
  while (offset < wasm.length) {
    const id = wasm[offset++];
    const lengthReader = new WasmReader(wasm.subarray(offset));
    const sectionLength = lengthReader.readU32();
    offset += lengthReader.offset;
    if (sectionLength > wasm.length - offset) throw new Error("Wasm section extends beyond the module");
    const section = new WasmReader(wasm.subarray(offset, offset + sectionLength));
    offset += sectionLength;
    if (id === 8) throw new Error("ABI v0 modules must not contain an implicit Wasm start section");
    if (id === 1) {
      const count = section.readCount(10000, "Wasm type section");
      for (let i = 0; i < count; i += 1) types.push(readFunctionType(section));
    } else if (id === 2) {
      const count = section.readCount(10000, "Wasm imports");
      for (let i = 0; i < count; i += 1) {
        const moduleName = section.readName();
        const name = section.readName();
        const kind = section.readByte();
        if (kind !== 0 || moduleName !== "mycelium_host_v0" || !["log", "ui_submit", "frame_submit"].includes(name)) {
          throw new Error(`unsupported Wasm import: ${moduleName}.${name}`);
        }
        const typeIndex = section.readU32();
        if (typeIndex >= types.length) throw new Error("Wasm import references an unknown function type");
        if (importedFunctions.some((item) => item.name === name)) throw new Error(`duplicate Wasm import: ${name}`);
        const type = types[typeIndex];
        const expected = name === "frame_submit" ? [["i32", "i32", "i32", "i32"], []] : [["i32", "i32"], []];
        if (!sameSignature(type, expected[0], expected[1])) throw new Error(`Wasm import ${name} has the wrong ABI v0 function signature`);
        importedFunctions.push({ name, type });
      }
    } else if (id === 3) {
      const count = section.readCount(100000, "Wasm functions");
      for (let i = 0; i < count; i += 1) {
        const typeIndex = section.readU32();
        if (typeIndex >= types.length) throw new Error("Wasm function references an unknown type");
        definedFunctions.push(types[typeIndex]);
      }
    } else if (id === 5) {
      const count = section.readCount(1, "Wasm memories");
      if (count !== 1) throw new Error("browser host requires exactly one defined Wasm memory");
      const flags = section.readU32();
      if (flags !== 1) throw new Error("browser host requires a non-shared 32-bit Wasm memory with a declared maximum");
      const minimum = section.readU32();
      const maximum = section.readU32();
      if (minimum > maximum || maximum > 1024) throw new Error("Wasm memory must be limited to at most 64 MiB");
      memoryLimits = { minimum, maximum };
    } else if (id === 7) {
      const count = section.readCount(10000, "Wasm exports");
      for (let i = 0; i < count; i += 1) {
        const name = section.readName();
        const kind = section.readByte();
        const index = section.readU32();
        if (exports.has(name)) throw new Error(`duplicate Wasm export: ${name}`);
        exports.set(name, { kind, index });
      }
    }
    if (section.remaining !== 0 && [1, 2, 3, 5, 7].includes(id)) throw new Error("Wasm section contains unparsed data");
  }

  if (!memoryLimits) throw new Error("browser host requires a defined, bounded Wasm memory");
  const functions = [...importedFunctions.map((item) => item.type), ...definedFunctions];
  const memory = exports.get("memory");
  if (!memory || memory.kind !== 2 || memory.index !== 0) throw new Error("guest must export its single linear memory");
  const expectedFunctions = new Map([
    ["mycelium_start", [[], ["i32"]]],
    ["mycelium_event", [["i32", "i32"], []]],
    ["mycelium_alloc", [["i32"], ["i32"]]],
    ["mycelium_dealloc", [["i32", "i32"], []]],
    ["mycelium_stop", [[], []]],
  ]);
  for (const [name, descriptor] of exports) {
    if (name === "memory") continue;
    if (name === "__data_end" || name === "__heap_base") {
      if (descriptor.kind !== 3) throw new Error(`Rust metadata export ${name} must be a global`);
      continue;
    }
    const expected = expectedFunctions.get(name);
    if (!expected || descriptor.kind !== 0) throw new Error(`unsupported Wasm export: ${name}`);
    const signature = functions[descriptor.index];
    if (!sameSignature(signature, expected[0], expected[1])) throw new Error(`Wasm export ${name} has the wrong ABI v0 function signature`);
  }
  if (!exports.has("mycelium_start")) throw new Error("guest must export mycelium_start");
  const eventNames = ["mycelium_event", "mycelium_alloc", "mycelium_dealloc"];
  const eventCount = eventNames.filter((name) => exports.has(name)).length;
  if (eventCount !== 0 && eventCount !== eventNames.length) throw new Error("guest has an incomplete event export group");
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
  eventExports = checkModuleShape(new Uint8Array(bytes));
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
