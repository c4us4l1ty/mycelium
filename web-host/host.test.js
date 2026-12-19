import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import {
  assertSelectedReleaseOrigin,
  canonicalJson,
  compareSemver,
  rejectDuplicateJsonKeys,
  sectionHasStartSection,
  validateRelease,
  validateUi,
  verifySignedRelease,
} from "./host.js";
import { normalizeReleaseOrigin, validateShortcut } from "./launcher.js";

const pin = { appId: "studio.demo", keyId: "a".repeat(64) };
const publisher = {
  format: "mycelium.publisher-key.v0",
  key_id: pin.keyId,
  algorithm: "Ed25519",
  public_key: "b".repeat(64),
};
const release = {
  payload: {
    format: "mycelium.release.v0",
    app: { id: pin.appId, name: "Demo", version: "0.1.0" },
    abi: "mycelium.host.v0",
    target: "wasm32-unknown-unknown",
    artifact: {
      path: "modules/app.wasm",
      media_type: "application/wasm",
      size: 8,
      sha256: "c".repeat(64),
    },
    capabilities: [],
  },
  release_hash: "d".repeat(64),
  signature: { algorithm: "Ed25519", key_id: pin.keyId, value: "e".repeat(128) },
};

const hex = (bytes) => [...new Uint8Array(bytes)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
const u32 = (number) => {
  const bytes = [];
  let value = number >>> 0;
  do { let byte = value & 0x7f; value >>>= 7; if (value) byte |= 0x80; bytes.push(byte); } while (value);
  return bytes;
};
const s32 = (number) => {
  const bytes = [];
  let value = number | 0;
  for (;;) {
    let byte = value & 0x7f;
    value >>= 7;
    const done = (value === 0 && (byte & 0x40) === 0) || (value === -1 && (byte & 0x40) !== 0);
    if (!done) byte |= 0x80;
    bytes.push(byte);
    if (done) return bytes;
  }
};
const wasmSection = (id, payload) => [id, ...u32(payload.length), ...payload];
const wasmName = (name) => { const bytes = [...new TextEncoder().encode(name)]; return [...u32(bytes.length), ...bytes]; };

function guestWithNetworkRequest(request = {
  abi: "mycelium.network-request.v0",
  type: "request",
  request_id: "login-1",
  url: "https://api.example/login",
  method: "POST",
  body: JSON.stringify({ email: "test@example.com" }),
}) {
  const requestBytes = [...new TextEncoder().encode(JSON.stringify(request))];
  const types = [5,
    0x60, 2, 0x7f, 0x7f, 1, 0x7f,
    0x60, 0, 1, 0x7f,
    0x60, 2, 0x7f, 0x7f, 0,
    0x60, 1, 0x7f, 1, 0x7f,
    0x60, 2, 0x7f, 0x7f, 0,
  ];
  const imports = [1, ...wasmName("mycelium_host_v0"), ...wasmName("network_request"), 0, 0];
  const exports = [5,
    ...wasmName("memory"), 2, 0,
    ...wasmName("mycelium_start"), 0, 1,
    ...wasmName("mycelium_event"), 0, 2,
    ...wasmName("mycelium_alloc"), 0, 3,
    ...wasmName("mycelium_dealloc"), 0, 4,
  ];
  const bodies = [
    [0, 0x41, ...s32(64), 0x41, ...s32(requestBytes.length), 0x10, 0, 0x0b],
    [0, 0x0b],
    [0, 0x41, ...s32(256), 0x0b],
    [0, 0x0b],
  ];
  const code = [bodies.length, ...bodies.flatMap((body) => [...u32(body.length), ...body])];
  const dataSection = [1, 0, 0x41, ...s32(64), 0x0b, ...u32(requestBytes.length), ...requestBytes];
  return new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    ...wasmSection(1, types), ...wasmSection(2, imports), ...wasmSection(3, [4, 1, 2, 3, 4]),
    ...wasmSection(5, [1, 1, 1, 0x80, 2]), ...wasmSection(7, exports),
    ...wasmSection(10, code), ...wasmSection(11, dataSection),
  ]);
}

function guestWithHostOutputs() {
  const ui = '{"abi":"mycelium.ui.v0","title":"Worker","elements":[]}';
  const log = "hello";
  const uiBytes = [...new TextEncoder().encode(ui)];
  const data = [...new TextEncoder().encode(log + ui), 24, 128, 220, 255];
  const logPointer = 64;
  const uiPointer = logPointer + log.length;
  const framePointer = uiPointer + uiBytes.length;
  const types = [3, 0x60, 2, 0x7f, 0x7f, 0, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 1, 0x7f];
  const imports = [3,
    ...wasmName("mycelium_host_v0"), ...wasmName("log"), 0, 0,
    ...wasmName("mycelium_host_v0"), ...wasmName("ui_submit"), 0, 0,
    ...wasmName("mycelium_host_v0"), ...wasmName("frame_submit"), 0, 1,
  ];
  const exports = [2, ...wasmName("memory"), 2, 0, ...wasmName("mycelium_start"), 0, 3];
  const body = [
    0,
    0x41, ...s32(logPointer), 0x41, ...s32(log.length), 0x10, 0,
    0x41, ...s32(uiPointer), 0x41, ...s32(uiBytes.length), 0x10, 1,
    0x41, ...s32(framePointer), 0x41, 1, 0x41, 1, 0x41, 4, 0x10, 2,
    0x41, 0, 0x0b,
  ];
  const code = [1, ...u32(body.length), ...body];
  const dataSection = [1, 0, 0x41, ...s32(64), 0x0b, ...u32(data.length), ...data];
  return new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    ...wasmSection(1, types), ...wasmSection(2, imports), ...wasmSection(3, [1, 2]),
    ...wasmSection(5, [1, 1, 1, 0x80, 2]), ...wasmSection(7, exports),
    ...wasmSection(10, code), ...wasmSection(11, dataSection),
  ]);
}

test("launcher shortcuts normalize HTTPS origins without becoming trust state", () => {
  assert.deepEqual(validateShortcut({ name: " Demo ", appId: "studio.demo", origin: "https://publisher.example/apps/demo" }), {
    appId: "studio.demo",
    name: "Demo",
    origin: "https://publisher.example/apps/demo/",
  });
  assert.throws(() => normalizeReleaseOrigin("http://publisher.example/apps/demo/"), /HTTPS/);
  assert.throws(() => normalizeReleaseOrigin("https://user:secret@publisher.example/apps/demo/"), /HTTPS/);
  assert.throws(() => validateShortcut({ name: "Demo", appId: "demo", origin: "https://publisher.example/" }), /app ID/);
});

test("browser rollback checker orders canonical SemVer and rejects malformed versions", () => {
  assert.equal(compareSemver("1.2.3", "1.2.3+build.7"), 0);
  assert.equal(compareSemver("1.2.4", "1.2.3"), 1);
  assert.equal(compareSemver("1.2.3-rc.2", "1.2.3-rc.10"), -1);
  assert.equal(compareSemver("1.2.3", "1.2.3-rc.10"), 1);
  assert.equal(compareSemver("1.2.3-alpha", "1.2.3-alpha.1"), -1);
  assert.throws(() => compareSemver("01.2.3", "1.2.3"), /canonical SemVer/);
  assert.throws(() => compareSemver("1.2.3-01", "1.2.3"), /noncanonical/);
});

test("canonical JSON sorts object keys and preserves array order", () => {
  assert.equal(canonicalJson({ z: 1, a: { y: true, b: "x" }, list: [2, 1] }),
    '{"a":{"b":"x","y":true},"list":[2,1],"z":1}');
  assert.throws(() => canonicalJson(-0), /safe canonical integers/);
  assert.throws(() => canonicalJson(String.fromCharCode(0xd800)), /unpaired surrogate/);
});

test("duplicate JSON names are rejected after escape decoding", () => {
  assert.throws(() => rejectDuplicateJsonKeys('{"field":1,"\\u0066ield":2}'), /duplicate field/);
  assert.doesNotThrow(() => rejectDuplicateJsonKeys('{"outer":{"one":1},"array":[true,null]}'));
  assert.throws(() => rejectDuplicateJsonKeys('{"unterminated":'), /invalid JSON/);
});

test("release must match the independently supplied app and key pin", () => {
  assert.deepEqual(validateRelease(release, publisher, pin), {
    appId: "studio.demo",
    artifactPath: "modules/app.wasm",
    networkOrigins: [],
  });
  assert.throws(() => validateRelease(release, publisher, { ...pin, appId: "studio.other" }), /pin/);
  assert.throws(() => validateRelease(release, publisher, { ...pin, keyId: "f".repeat(64) }), /pin/);
});

test("browser verifier authenticates JCS release hashes and Ed25519 signatures", async () => {
  const keyPair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const publicRaw = new Uint8Array(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const keyId = hex(await crypto.subtle.digest("SHA-256", publicRaw));
  const trustedPublisher = {
    format: "mycelium.publisher-key.v0",
    key_id: keyId,
    algorithm: "Ed25519",
    public_key: hex(publicRaw),
  };
  const trustedPin = { appId: "studio.demo", keyId };
  const artifact = new TextEncoder().encode("wasm bytes");
  const signed = structuredClone(release);
  signed.payload.artifact.size = artifact.byteLength;
  signed.payload.artifact.sha256 = hex(await crypto.subtle.digest("SHA-256", artifact));
  signed.signature.key_id = keyId;
  const canonical = new TextEncoder().encode(canonicalJson(signed.payload));
  signed.release_hash = hex(await crypto.subtle.digest("SHA-256", canonical));
  signed.signature.value = hex(await crypto.subtle.sign({ name: "Ed25519" }, keyPair.privateKey, canonical));
  assert.deepEqual(await verifySignedRelease(signed, trustedPublisher, trustedPin), {
    appId: "studio.demo",
    artifactPath: "modules/app.wasm",
    networkOrigins: [],
  });
  const tampered = structuredClone(signed);
  tampered.payload.app.name = "Changed after signing";
  await assert.rejects(verifySignedRelease(tampered, trustedPublisher, trustedPin), /digest does not match/);
});

test("signed release origins constrain launch location while legacy releases remain compatible", () => {
  const constrained = structuredClone(release);
  constrained.payload.origins = ["https://publisher.example/apps/demo/"];
  assert.deepEqual(validateRelease(constrained, publisher, pin), {
    appId: "studio.demo",
    artifactPath: "modules/app.wasm",
    networkOrigins: [],
  });
  assert.doesNotThrow(() => assertSelectedReleaseOrigin(constrained, "https://publisher.example/apps/demo/"));
  assert.throws(() => assertSelectedReleaseOrigin(constrained, "https://mirror.example/apps/demo/"), /not authorized/);
  assert.doesNotThrow(() => assertSelectedReleaseOrigin(release, "https://mirror.example/apps/demo/"));
  for (const origins of [[], ["http://publisher.example/demo/"], ["https://publisher.example/demo"],
    ["https://publisher.example/demo/", "https://publisher.example/demo/"]]) {
    const invalid = structuredClone(release);
    invalid.payload.origins = origins;
    assert.throws(() => validateRelease(invalid, publisher, pin), /origin/);
  }
});

test("web host rejects capabilities, unsafe paths, and unrecognized fields", () => {
  const networkRelease = structuredClone(release);
  networkRelease.payload.capabilities = [{ type: "network_egress", origins: ["https://api.example"] }];
  assert.deepEqual(validateRelease(networkRelease, publisher, pin).networkOrigins, ["https://api.example"]);
  for (const origins of [["http://api.example"], ["https://localhost"], ["https://127.0.0.1"],
    ["https://api.example", "https://api.example"]]) {
    const denied = structuredClone(release);
    denied.payload.capabilities = [{ type: "network_egress", origins }];
    assert.throws(() => validateRelease(denied, publisher, pin), /origins/);
  }
  const storageRelease = structuredClone(release);
  storageRelease.payload.capabilities = [{ type: "local_storage", quota_bytes: 1024 }];
  assert.throws(() => validateRelease(storageRelease, publisher, pin), /denies local storage/);
  const traversalRelease = structuredClone(release);
  traversalRelease.payload.artifact.path = "../app.wasm";
  assert.throws(() => validateRelease(traversalRelease, publisher, pin), /safe relative/);
  const unknownFieldRelease = structuredClone(release);
  unknownFieldRelease.payload.unreviewed = true;
  assert.throws(() => validateRelease(unknownFieldRelease, publisher, pin), /unknown fields/);
});

test("Wasm section scan detects implicit start sections", () => {
  const header = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0];
  assert.equal(sectionHasStartSection(new Uint8Array(header)), false);
  assert.equal(sectionHasStartSection(new Uint8Array([...header, 8, 1, 0])), true);
  assert.throws(() => sectionHasStartSection(new Uint8Array([...header, 8, 4, 0])), /extends beyond/);
});

test("browser worker starts a basic Wasm guest and refuses unsupported events", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const messages = [];
  const self = {};
  const context = vm.createContext({
    self,
    postMessage: (message) => messages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
  });
  vm.runInContext(workerSource, context);
  const minimalGuest = new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    1, 5, 1, 0x60, 0, 1, 0x7f,
    3, 2, 1, 0,
    5, 5, 1, 1, 1, 0x80, 2,
    7, 27, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0,
    14, 109, 121, 99, 101, 108, 105, 117, 109, 95, 115, 116, 97, 114, 116, 0, 0,
    10, 6, 1, 4, 0, 0x41, 0, 0x0b,
  ]);
  assert.equal(WebAssembly.validate(minimalGuest), true);
  await self.onmessage({ data: { type: "init", bytes: minimalGuest.buffer } });
  assert.equal(messages[0].type, "started");
  assert.equal(messages[0].status, 0);
  assert.equal(messages[0].events, false);
  await self.onmessage({ data: { type: "event", event: { abi: "mycelium.event.v0", type: "button_activate", target_id: "go" } } });
  assert.equal(messages[1].type, "error");
  assert.match(messages[1].message, /does not support event delivery/);
});

test("compiled Rust SDK fixture runs within the browser-host module profile when CI supplies it", async (t) => {
  const fixturePath = process.env.MYCELIUM_RUST_FIXTURE_WASM;
  if (!fixturePath) {
    t.skip("CI did not supply the compiled Rust guest fixture");
    return;
  }
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const messages = [];
  const self = {};
  const context = vm.createContext({
    self,
    postMessage: (message) => messages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
  });
  vm.runInContext(workerSource, context);
  const wasm = new Uint8Array(readFileSync(fixturePath));
  assert.equal(WebAssembly.validate(wasm), true);
  await self.onmessage({ data: { type: "init", bytes: wasm.buffer } });
  const started = messages.find((message) => message.type === "started");
  assert.ok(started, JSON.stringify(messages));
  assert.equal(started.status, 0);
  assert.equal(started.events, true);
  assert.ok(messages.some((message) => message.type === "log" && message.text === "Rust guest fixture started"));
  assert.ok(messages.some((message) => message.type === "ui" && JSON.parse(message.json).title === "Rust SDK fixture"));
});

test("browser worker rejects wrong ABI signatures, unbounded-size memory, and unknown imports", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const run = async (bytes) => {
    const messages = [];
    const self = {};
    const context = vm.createContext({
      self,
      postMessage: (message) => messages.push(message),
      WebAssembly,
      TextDecoder,
      TextEncoder,
      Uint8Array,
      Number,
      Error,
    });
    vm.runInContext(workerSource, context);
    await self.onmessage({ data: { type: "init", bytes: bytes.buffer } });
    return messages;
  };

  const wrongSignature = new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    1, 5, 1, 0x60, 0, 1, 0x7e,
    3, 2, 1, 0,
    5, 5, 1, 1, 1, 0x80, 2,
    7, 27, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0,
    14, 109, 121, 99, 101, 108, 105, 117, 109, 95, 115, 116, 97, 114, 116, 0, 0,
    10, 6, 1, 4, 0, 0x42, 0, 0x0b,
  ]);
  assert.equal(WebAssembly.validate(wrongSignature), true);
  const signatureResult = await run(wrongSignature);
  assert.equal(signatureResult[0].type, "error");
  assert.match(signatureResult[0].message, /wrong ABI v0 function signature/);

  const tooLargeMemory = new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    1, 5, 1, 0x60, 0, 1, 0x7f,
    3, 2, 1, 0,
    5, 5, 1, 1, 1, 0x81, 0x08,
    7, 27, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0,
    14, 109, 121, 99, 101, 108, 105, 117, 109, 95, 115, 116, 97, 114, 116, 0, 0,
    10, 6, 1, 4, 0, 0x41, 0, 0x0b,
  ]);
  assert.equal(WebAssembly.validate(tooLargeMemory), true);
  const memoryResult = await run(tooLargeMemory);
  assert.equal(memoryResult[0].type, "error");
  assert.match(memoryResult[0].message, /64 MiB/);

  const unknownImport = guestWithHostOutputs();
  const importName = [...new TextEncoder().encode("frame_submit")];
  const importOffset = unknownImport.findIndex((byte, index) => importName.every((value, i) => unknownImport[index + i] === value));
  assert.notEqual(importOffset, -1);
  unknownImport[importOffset + importName.length - 1] = "x".charCodeAt(0);
  assert.equal(WebAssembly.validate(unknownImport), true);
  const importResult = await run(unknownImport);
  assert.equal(importResult[0].type, "error");
  assert.match(importResult[0].message, /unsupported Wasm import/);
});

test("browser HTTPS capability enforces grants, bounds, CORS, and credential-free POST", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const messages = [];
  const requests = [];
  const self = {};
  const context = vm.createContext({
    self,
    postMessage: (message) => messages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
    URL,
    AbortController,
    Date,
    setTimeout,
    clearTimeout,
    fetch: async (url, options) => {
      requests.push({ url, options });
      return new Response('{"token":"test-session"}', { status: 200, headers: { "Content-Type": "application/json" } });
    },
  });
  vm.runInContext(workerSource, context);
  const guest = guestWithNetworkRequest();
  assert.equal(WebAssembly.validate(guest), true);
  await self.onmessage({ data: { type: "init", bytes: guest.buffer, networkOrigins: ["https://api.example"] } });
  await new Promise((resolve) => setTimeout(resolve, 20));
  assert.equal(messages.find((message) => message.type === "started").status, 0);
  assert.equal(messages.find((message) => message.type === "network_complete").status, 200);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://api.example/login");
  assert.equal(requests[0].options.method, "POST");
  assert.equal(requests[0].options.credentials, "omit");
  assert.equal(requests[0].options.redirect, "error");
  assert.equal(requests[0].options.mode, "cors");
  assert.equal(requests[0].options.body, '{"email":"test@example.com"}');

  const offlineMessages = [];
  const offlineSelf = {};
  vm.runInContext(workerSource, vm.createContext({
    self: offlineSelf,
    postMessage: (message) => offlineMessages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
    URL,
    AbortController,
    Date,
    setTimeout,
    clearTimeout,
    fetch: async () => { throw new TypeError("offline"); },
  }));
  const offlineGuest = guestWithNetworkRequest();
  await offlineSelf.onmessage({ data: {
    type: "init", bytes: offlineGuest.buffer, networkOrigins: ["https://api.example"],
  } });
  await new Promise((resolve) => setTimeout(resolve, 20));
  assert.equal(offlineMessages.find((message) => message.type === "network_complete").status, 0);

  const deniedMessages = [];
  const deniedSelf = {};
  vm.runInContext(workerSource, vm.createContext({
    self: deniedSelf,
    postMessage: (message) => deniedMessages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
    URL,
  }));
  await deniedSelf.onmessage({ data: { type: "init", bytes: guest.buffer, networkOrigins: [] } });
  assert.match(deniedMessages[0].message, /without a user-granted network capability/);

  const wrongOriginMessages = [];
  const wrongOriginSelf = {};
  vm.runInContext(workerSource, vm.createContext({
    self: wrongOriginSelf,
    postMessage: (message) => wrongOriginMessages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
    URL,
  }));
  const wrongOriginGuest = guestWithNetworkRequest({
    abi: "mycelium.network-request.v0", type: "request", request_id: "bad-origin",
    url: "https://attacker.example/collect", method: "POST", body: "{}",
  });
  await wrongOriginSelf.onmessage({ data: {
    type: "init", bytes: wrongOriginGuest.buffer, networkOrigins: ["https://api.example"],
  } });
  assert.match(wrongOriginMessages[0].message, /outside the granted HTTPS origins/);
});

test("browser worker bounds and forwards guest logs, UI, and RGBA frames", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const messages = [];
  const self = {};
  const context = vm.createContext({
    self,
    postMessage: (message) => messages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
  });
  vm.runInContext(workerSource, context);
  const guest = guestWithHostOutputs();
  assert.equal(WebAssembly.validate(guest), true);
  await self.onmessage({ data: { type: "init", bytes: guest.buffer } });
  assert.deepEqual(messages.map((message) => message.type), ["log", "ui", "frame", "started"]);
  assert.equal(messages[0].text, "hello");
  assert.equal(JSON.parse(messages[1].json).title, "Worker");
  assert.equal(messages[2].width, 1);
  assert.deepEqual([...new Uint8Array(messages[2].rgba)], [24, 128, 220, 255]);
  assert.equal(messages[3].status, 0);
});

test("UI validation bounds safe structured controls and rejects duplicate IDs", () => {
  assert.equal(validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"}]}').elements.length, 1);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"},{"type":"input","id":"go","label":"Name"}]}'), /duplicated/);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"text","text":"<img src=x>" ,"html":true}]}'), /unknown fields/);
});
