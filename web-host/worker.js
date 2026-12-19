const MAX_LOG_BYTES = 8192;
const MAX_UI_BYTES = 32768;
const MAX_FRAME_BYTES = 16 * 1024 * 1024;
const MAX_DIMENSION = 4096;
const MAX_WASM_TABLES = 4;
const MAX_WASM_TABLE_ELEMENTS = 4096;
const MAX_NETWORK_REQUEST_BYTES = 64 * 1024;
const MAX_NETWORK_RESPONSE_BYTES = 2 * 1024;
const MAX_NETWORK_PENDING = 4;
const MAX_NETWORK_PER_MINUTE = 30;
const NETWORK_TIMEOUT_MS = 5000;
const decoder = new TextDecoder("utf-8", { fatal: true });
let instance;
let memory;
let eventExports = false;
let networkOrigins = new Set();
let networkRequests = [];
let pendingNetworkRequests = new Set();
let guestReady = false;
let guestActivated = false;
let startupMessages = [];
let startupNetworkRequests = [];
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

function sendGuestMessage(message, transfer = []) {
  if (guestActivated) postMessage(message, transfer);
  else startupMessages.push({ message, transfer });
}

function activateGuest() {
  if (!guestReady) throw new Error("guest cannot be activated before successful startup");
  if (guestActivated) throw new Error("guest is already active");
  guestActivated = true;
  for (const { message, transfer } of startupMessages) postMessage(message, transfer);
  startupMessages = [];
  const requests = startupNetworkRequests;
  startupNetworkRequests = [];
  for (const request of requests) void performNetworkRequest(request);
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

function checkModuleShape(bytes, networkGranted) {
  const wasm = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (wasm.length < 8 || wasm[0] !== 0 || wasm[1] !== 0x61 || wasm[2] !== 0x73 || wasm[3] !== 0x6d) {
    throw new Error("artifact is not a Wasm module");
  }
  const types = [];
  const importedFunctions = [];
  const definedFunctions = [];
  const exports = new Map();
  const standardSections = new Set();
  const sectionRanks = new Map([[1, 1], [2, 2], [3, 3], [4, 4], [5, 5], [6, 6], [7, 7], [8, 8], [9, 9], [12, 10], [10, 11], [11, 12]]);
  let lastSectionRank = 0;
  let memoryLimits = null;
  let offset = 8;
  while (offset < wasm.length) {
    const id = wasm[offset++];
    if (id !== 0) {
      const rank = sectionRanks.get(id);
      if (rank === undefined) throw new Error(`unsupported Wasm section: ${id}`);
      if (standardSections.has(id) || rank <= lastSectionRank) throw new Error("Wasm standard sections are duplicated or out of order");
      standardSections.add(id);
      lastSectionRank = rank;
    }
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
        if (kind !== 0 || moduleName !== "mycelium_host_v0" || !["log", "ui_submit", "frame_submit", "network_request"].includes(name)) {
          throw new Error(`unsupported Wasm import: ${moduleName}.${name}`);
        }
        const typeIndex = section.readU32();
        if (typeIndex >= types.length) throw new Error("Wasm import references an unknown function type");
        if (importedFunctions.some((item) => item.name === name)) throw new Error(`duplicate Wasm import: ${name}`);
        const type = types[typeIndex];
        const expected = name === "frame_submit" ? [["i32", "i32", "i32", "i32"], []]
          : name === "network_request" ? [["i32", "i32"], ["i32"]] : [["i32", "i32"], []];
        if (!sameSignature(type, expected[0], expected[1])) throw new Error(`Wasm import ${name} has the wrong ABI v0 function signature`);
        if (name === "network_request" && !networkGranted) throw new Error("guest imports network_request without a user-granted network capability");
        importedFunctions.push({ name, type });
      }
    } else if (id === 3) {
      const count = section.readCount(100000, "Wasm functions");
      for (let i = 0; i < count; i += 1) {
        const typeIndex = section.readU32();
        if (typeIndex >= types.length) throw new Error("Wasm function references an unknown type");
        definedFunctions.push(types[typeIndex]);
      }
    } else if (id === 4) {
      const count = section.readCount(MAX_WASM_TABLES, "Wasm tables");
      for (let i = 0; i < count; i += 1) {
        const elementType = section.readByte();
        if (elementType !== 0x70 && elementType !== 0x6f) throw new Error("unsupported Wasm table element type");
        const flags = section.readU32();
        if (flags !== 1) throw new Error("browser host requires each Wasm table to declare a non-shared 32-bit maximum");
        const minimum = section.readU32();
        const maximum = section.readU32();
        if (minimum > maximum || maximum > MAX_WASM_TABLE_ELEMENTS) {
          throw new Error(`Wasm tables must be limited to at most ${MAX_WASM_TABLE_ELEMENTS} elements`);
        }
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
    if (section.remaining !== 0 && [1, 2, 3, 4, 5, 7].includes(id)) throw new Error("Wasm section contains unparsed data");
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
  const hasEventExports = eventCount === eventNames.length;
  const networkImported = importedFunctions.some((item) => item.name === "network_request");
  if (networkImported && !hasEventExports) throw new Error("network capability requires the complete guest event export group");
  return { eventExports: hasEventExports, networkImported };
}

function isLocalOrIpHost(hostname) {
  // URL canonicalization folds alternate IPv4 spellings (127.1, integer, hex,
  // octal) into dotted decimal. Block all IP literals, not only private ranges;
  // this is defense in depth and does not constrain DNS resolution/rebinding.
  const host = hostname.toLowerCase().replace(/\.+$/, "");
  return host.startsWith("[") || /^\d+(?:\.\d+){3}$/.test(host) ||
    host === "localhost" || host.endsWith(".localhost") ||
    [".local", ".internal", ".lan", ".home", ".home.arpa", ".corp", ".intranet"].some((suffix) => host.endsWith(suffix));
}

function rejectDuplicateRequestKeys(text) {
  let offset = 0;
  const whitespace = () => { while ([" ", "\t", "\n", "\r"].includes(text[offset])) offset += 1; };
  const stringToken = () => {
    const start = offset;
    if (text[offset++] !== '"') throw new Error("network request JSON is invalid");
    while (offset < text.length) {
      const char = text[offset++];
      if (char === '"') return JSON.parse(text.slice(start, offset));
      if (char === "\\") offset += 1;
    }
    throw new Error("network request JSON is invalid");
  };
  whitespace();
  if (text[offset++] !== "{") throw new Error("network request must be an object");
  whitespace();
  const keys = new Set();
  if (text[offset] === "}") return;
  for (;;) {
    whitespace();
    const key = stringToken();
    if (keys.has(key)) throw new Error("network request contains a duplicate field");
    keys.add(key);
    whitespace();
    if (text[offset++] !== ":") throw new Error("network request JSON is invalid");
    whitespace();
    let nested = 0;
    let inString = false;
    for (; offset < text.length; offset += 1) {
      const char = text[offset];
      if (inString) {
        if (char === "\\") offset += 1;
        else if (char === '"') inString = false;
      } else if (char === '"') inString = true;
      else if (char === "{" || char === "[") nested += 1;
      else if (char === "}" || char === "]") {
        if (nested === 0) break;
        nested -= 1;
      } else if (char === "," && nested === 0) break;
    }
    whitespace();
    if (text[offset] === "}") return;
    if (text[offset++] !== ",") throw new Error("network request JSON is invalid");
  }
}

function parseNetworkRequest(pointer, length) {
  if (networkOrigins.size === 0 || !eventExports) throw new Error("network request attempted without a granted network capability and event ABI");
  const bytes = guestRange(pointer, length, MAX_NETWORK_REQUEST_BYTES);
  let requestText;
  let request;
  try {
    requestText = decoder.decode(bytes);
    rejectDuplicateRequestKeys(requestText);
    request = JSON.parse(requestText);
  } catch { throw new Error("network request is not valid UTF-8 JSON without duplicate fields"); }
  if (!request || typeof request !== "object" || Array.isArray(request)) throw new Error("network request must be an object");
  const keys = Object.keys(request).sort();
  const required = ["abi", "method", "request_id", "type", "url"].sort();
  const allowed = new Set([...required, "body", "authorization"]);
  if (keys.some((key) => !allowed.has(key)) || required.some((key) => !Object.hasOwn(request, key))) {
    throw new Error("network request has missing or unknown fields");
  }
  if (request.abi !== "mycelium.network-request.v0" || request.type !== "request" ||
      typeof request.request_id !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(request.request_id)) {
    throw new Error("network request envelope is invalid");
  }
  if (typeof request.url !== "string" || request.url.length > 2048) throw new Error("network request URL is invalid");
  let url;
  try { url = new URL(request.url); } catch { throw new Error("network request URL is invalid"); }
  if (url.protocol !== "https:" || url.username || url.password || url.hash || url.href !== request.url ||
      !networkOrigins.has(url.origin) || isLocalOrIpHost(url.hostname)) {
    throw new Error("network request URL is outside the granted HTTPS origins");
  }
  if (request.method !== "GET" && request.method !== "POST") throw new Error("network request method must be GET or POST");
  const body = request.body ?? "";
  if (typeof body !== "string" || new TextEncoder().encode(body).byteLength > MAX_NETWORK_REQUEST_BYTES ||
      (request.method === "GET" && Object.hasOwn(request, "body")) ||
      (request.method === "POST" && (!Object.hasOwn(request, "body") || body.length === 0))) {
    throw new Error("network request body is invalid or too large");
  }
  if (request.method === "POST") {
    try { JSON.parse(body); } catch { throw new Error("POST network request body must be valid JSON"); }
  }
  if (request.authorization !== undefined &&
      (typeof request.authorization !== "string" || request.authorization.length > 4096 ||
       !/^Bearer [A-Za-z0-9._~+/-]+=*$/.test(request.authorization))) {
    throw new Error("network request authorization must be a bounded Bearer token");
  }
  if (pendingNetworkRequests.has(request.request_id)) throw new Error("network request ID is already pending");
  const now = Date.now();
  networkRequests = networkRequests.filter((time) => now - time < 60_000);
  if (pendingNetworkRequests.size >= MAX_NETWORK_PENDING || networkRequests.length >= MAX_NETWORK_PER_MINUTE) {
    throw new Error("network capability request rate or concurrency limit exceeded");
  }
  networkRequests.push(now);
  pendingNetworkRequests.add(request.request_id);
  return { requestId: request.request_id, url, method: request.method, body, authorization: request.authorization };
}

async function readNetworkResponse(response) {
  const declared = response.headers.get("Content-Length");
  if (declared !== null && (!/^[0-9]+$/.test(declared) || Number(declared) > MAX_NETWORK_RESPONSE_BYTES)) {
    throw new Error("network response exceeds the host limit");
  }
  if (!response.body) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.byteLength > MAX_NETWORK_RESPONSE_BYTES) throw new Error("network response exceeds the host limit");
    return decoder.decode(bytes);
  }
  const reader = response.body.getReader();
  const decoderStream = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let text = "";
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > MAX_NETWORK_RESPONSE_BYTES) {
      await reader.cancel();
      throw new Error("network response exceeds the host limit");
    }
    text += decoderStream.decode(value, { stream: true });
  }
  return text + decoderStream.decode();
}

async function performNetworkRequest(request) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), NETWORK_TIMEOUT_MS);
  let result;
  try {
    const headers = {
      ...(request.method === "POST" ? { "Content-Type": "application/json" } : {}),
      ...(request.authorization ? { Authorization: request.authorization } : {}),
    };
    const response = await fetch(request.url.href, {
      method: request.method,
      headers,
      ...(request.method === "POST" ? { body: request.body } : {}),
      mode: "cors",
      credentials: "omit",
      redirect: "error",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      signal: controller.signal,
    });
    result = { status: response.status, body: await readNetworkResponse(response) };
  } catch {
    controller.abort();
    result = { status: 0, body: "" };
  } finally {
    clearTimeout(timeout);
    pendingNetworkRequests.delete(request.requestId);
  }
  try {
    postMessage({ type: "network_callback_start", request_id: request.requestId });
    dispatchEvent({
      abi: "mycelium.event.v0",
      type: "network_response",
      request_id: request.requestId,
      status: result.status,
      body: result.body,
    });
    postMessage({ type: "network_complete", request_id: request.requestId, status: result.status });
  } catch (error) {
    postMessage({ type: "error", message: error?.message || "network response delivery failed" });
  }
}

function importsForGuest() {
  return {
    mycelium_host_v0: {
      log(pointer, length) {
        const bytes = guestRange(pointer, length, MAX_LOG_BYTES);
        const text = decoder.decode(bytes);
        accountOutput(bytes.byteLength);
        sendGuestMessage({ type: "log", text });
      },
      ui_submit(pointer, length) {
        const bytes = guestRange(pointer, length, MAX_UI_BYTES);
        const json = decoder.decode(bytes);
        accountOutput(bytes.byteLength);
        sendGuestMessage({ type: "ui", json });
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
        sendGuestMessage({ type: "frame", width: w, height: h, stride: rowStride, rgba: bytes.buffer }, [bytes.buffer]);
      },
      network_request(pointer, length) {
        const request = parseNetworkRequest(pointer, length);
        if (guestActivated) void performNetworkRequest(request);
        else startupNetworkRequests.push(request);
        return 0;
      },
    },
  };
}

async function initialize(bytes, grantedOrigins) {
  resetOutputBudget();
  networkOrigins = new Set();
  networkRequests = [];
  pendingNetworkRequests = new Set();
  guestReady = false;
  guestActivated = false;
  startupMessages = [];
  startupNetworkRequests = [];
  if (!Array.isArray(grantedOrigins) || grantedOrigins.length > 64 ||
      grantedOrigins.some((origin) => typeof origin !== "string" || new URL(origin).origin !== origin || new URL(origin).protocol !== "https:")) {
    throw new Error("host supplied an invalid network capability grant");
  }
  networkOrigins = new Set(grantedOrigins);
  const shape = checkModuleShape(new Uint8Array(bytes), networkOrigins.size > 0);
  const module = await WebAssembly.compile(bytes);
  eventExports = shape.eventExports;
  instance = await WebAssembly.instantiate(module, importsForGuest());
  memory = instance.exports.memory;
  if (!(memory instanceof WebAssembly.Memory)) throw new Error("guest memory export is invalid");
  const status = instance.exports.mycelium_start();
  if (!Number.isInteger(status)) throw new Error("mycelium_start returned a non-integer status");
  if (status === 0) guestReady = true;
  else {
    startupMessages = [];
    startupNetworkRequests = [];
    pendingNetworkRequests.clear();
  }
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
    if (event.data?.type === "init") await initialize(event.data.bytes, event.data.networkOrigins ?? []);
    else if (event.data?.type === "activate") activateGuest();
    else if (event.data?.type === "event") {
      if (!guestActivated) throw new Error("guest is not active");
      dispatchEvent(event.data.event);
    } else throw new Error("unknown browser-host worker message");
  } catch (error) {
    postMessage({ type: "error", message: error?.message || "guest execution failed" });
  }
};
