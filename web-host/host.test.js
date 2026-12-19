import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import {
  admitGuestEvent,
  assertSelectedReleaseOrigin,
  canonicalJson,
  compareSemver,
  rejectDuplicateJsonKeys,
  sectionHasStartSection,
  validateRelease,
  validateUi,
  verifyArtifactCommitment,
  verifySignedRelease,
} from "./host.js";
import { normalizeReleaseOrigin, validateShortcut } from "./launcher.js";
import { checkDeployment, inspectDeploymentResponse } from "./check-deployment.js";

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
const sharedVectorRoot = new URL("../tests/vectors/release-v0/", import.meta.url);
const sharedRelease = JSON.parse(readFileSync(new URL("release.json", sharedVectorRoot), "utf8"));
const sharedPublisher = JSON.parse(readFileSync(new URL("publisher.public.json", sharedVectorRoot), "utf8"));
const sharedTrustPin = JSON.parse(readFileSync(new URL("trust-pin.json", sharedVectorRoot), "utf8"));
const sharedArtifact = readFileSync(new URL("app.wasm", sharedVectorRoot));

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

function findSectionOffset(bytes, targetId) {
  let offset = 8;
  while (offset < bytes.length) {
    const sectionOffset = offset;
    const id = bytes[offset++];
    let size = 0;
    let shift = 0;
    for (;;) {
      const byte = bytes[offset++];
      size += (byte & 0x7f) * 2 ** shift;
      if ((byte & 0x80) === 0) break;
      shift += 7;
    }
    if (id === targetId) return sectionOffset;
    offset += size;
  }
  return -1;
}

function guestWithTables(tables = []) {
  const sections = [
    wasmSection(1, [1, 0x60, 0, 1, 0x7f]),
    wasmSection(3, [1, 0]),
  ];
  if (tables.length > 0) {
    const tablePayload = [
      ...u32(tables.length),
      ...tables.flatMap(({ minimum = 1, maximum, elementType = 0x70 }) => [
        elementType,
        ...u32(maximum === undefined ? 0 : 1),
        ...u32(minimum),
        ...(maximum === undefined ? [] : u32(maximum)),
      ]),
    ];
    sections.push(wasmSection(4, tablePayload));
  }
  sections.push(
    wasmSection(5, [1, 1, ...u32(1), ...u32(1024)]),
    wasmSection(7, [2, ...wasmName("memory"), 2, 0, ...wasmName("mycelium_start"), 0, 0]),
    wasmSection(10, [1, 4, 0, 0x41, 0, 0x0b]),
  );
  return new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, ...sections.flat()]);
}

function guestWithNetworkRequest(request = {
  abi: "mycelium.network-request.v0",
  type: "request",
  request_id: "login-1",
  url: "https://api.example/login",
  method: "POST",
  body: JSON.stringify({ email: "test@example.com" }),
}, startupStatus = 0) {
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
    [0, 0x41, ...s32(64), 0x41, ...s32(requestBytes.length), 0x10, 0, 0x1a, 0x41, ...s32(startupStatus), 0x0b],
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

function guestWithHostOutputs(startupStatus = 0) {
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
    0x41, ...s32(startupStatus), 0x0b,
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

test("deployment smoke check enforces exact origin and security-header policy", async () => {
  const baseUrl = "https://runtime.example.com/web-host/";
  const options = {
    connectOrigins: ["https://publisher.example", "https://api.example"],
    frameAncestors: ["https://www.example.com"],
  };
  const responseFor = (url, overrides = {}) => new Response("", {
    status: 200,
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; worker-src 'self'; connect-src 'self' https://publisher.example https://api.example; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors https://www.example.com; form-action 'self'",
      "Origin-Agent-Cluster": "?1",
      "X-Content-Type-Options": "nosniff",
      "Referrer-Policy": "no-referrer",
      "Permissions-Policy": "camera=(), microphone=(), geolocation=(), usb=(), payment=()",
      ...overrides,
    },
  });
  const good = responseFor();
  assert.deepEqual(inspectDeploymentResponse(`${baseUrl}index.html`, good, "text/html", options), []);
  assert.match(inspectDeploymentResponse(`${baseUrl}index.html`, responseFor(undefined, {
    "Content-Security-Policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; worker-src 'self'; connect-src *; object-src 'none'; base-uri 'none'; frame-ancestors *; form-action 'self'",
  }), "text/html", options).join(" "), /connect-src must be exactly.*frame-ancestors must exactly/);
  assert.match(inspectDeploymentResponse(`${baseUrl}index.html`, responseFor(undefined, {
    "Origin-Agent-Cluster": "?0",
  }), "text/html", options).join(" "), /Origin-Agent-Cluster/);
  assert.match(inspectDeploymentResponse(`${baseUrl}index.html`, responseFor(undefined, {
    "Content-Security-Policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; script-src-elem *; style-src 'self'; worker-src 'self'; connect-src 'self' https://publisher.example https://api.example; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors https://www.example.com; form-action 'self'",
  }), "text/html", options).join(" "), /script-src-elem is outside/);

  const requests = [];
  const report = await checkDeployment(baseUrl, options, async (url, init) => {
    requests.push([url, init]);
    const file = new URL(url).pathname.split("/").pop();
    const types = { "index.html": "text/html", "launcher.html": "text/html", "host.js": "text/javascript", "worker.js": "text/javascript", "launcher.js": "text/javascript", "host.css": "text/css" };
    return responseFor(url, { "Content-Type": types[file] });
  });
  assert.equal(report.checked.length, 6);
  assert.ok(requests.every(([, init]) => init.redirect === "manual" && init.cache === "no-store"));
  await assert.rejects(checkDeployment("http://runtime.example.com/web-host/", options), /must be HTTPS/);
  assert.match(inspectDeploymentResponse("https://runtime.example.com/index.html", responseFor(), "text/html", {
    ...options,
    frameAncestors: ["https://attacker.example"],
  }).join(" "), /frame-ancestors must exactly match/);
});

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

test("host limits guest UI events to 120 per rolling minute", () => {
  const timestamps = [];
  for (let index = 0; index < 120; index += 1) assert.equal(admitGuestEvent(timestamps, index * 100), true);
  assert.equal(admitGuestEvent(timestamps, 12_000), false);
  assert.equal(admitGuestEvent(timestamps, 60_000), true, "events outside the rolling window free budget");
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
  const atLimitArtifact = structuredClone(release);
  atLimitArtifact.payload.artifact.size = 64 * 1024 * 1024;
  assert.doesNotThrow(() => validateRelease(atLimitArtifact, publisher, pin));
  const oversizedArtifact = structuredClone(release);
  oversizedArtifact.payload.artifact.size = 64 * 1024 * 1024 + 1;
  assert.throws(() => validateRelease(oversizedArtifact, publisher, pin), /size limit/);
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

test("shared Rust/browser release vector authenticates the pin, JCS signature, and artifact", async () => {
  const trustedPin = { appId: sharedTrustPin.app_id, keyId: sharedTrustPin.key_id };
  assert.deepEqual(await verifySignedRelease(sharedRelease, sharedPublisher, trustedPin), {
    appId: sharedTrustPin.app_id,
    artifactPath: "app.wasm",
    networkOrigins: [],
  });
  await verifyArtifactCommitment(sharedRelease, sharedArtifact);

  const tamperedRelease = structuredClone(sharedRelease);
  tamperedRelease.payload.app.name += " altered";
  await assert.rejects(verifySignedRelease(tamperedRelease, sharedPublisher, trustedPin), /digest does not match/);

  const tamperedArtifact = Buffer.from(sharedArtifact);
  tamperedArtifact[7] ^= 1;
  await assert.rejects(verifyArtifactCommitment(sharedRelease, tamperedArtifact), /artifact digest/);

  const wrongPin = { ...trustedPin, appId: "test.someone-else" };
  assert.throws(() => validateRelease(sharedRelease, sharedPublisher, wrongPin), /pin/);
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

test("PDF targets and PDF artifacts are rejected by the browser release profile", () => {
  const pdfTarget = structuredClone(release);
  pdfTarget.payload.target = "application/pdf";
  assert.throws(() => validateRelease(pdfTarget, publisher, pin), /unsupported release format, ABI, or target/);

  const pdfArtifact = structuredClone(release);
  pdfArtifact.payload.artifact.media_type = "application/pdf";
  assert.throws(() => validateRelease(pdfArtifact, publisher, pin), /artifact descriptor is invalid/);
});

test("web host rejects capabilities, unsafe paths, and unrecognized fields", () => {
  const networkRelease = structuredClone(release);
  networkRelease.payload.capabilities = [{ type: "network_egress", origins: ["https://api.example"] }];
  assert.deepEqual(validateRelease(networkRelease, publisher, pin).networkOrigins, ["https://api.example"]);
  for (const origins of [["http://api.example"], ["https://localhost"], ["https://localhost."],
    ["https://runtime.local."], ["https://service.lan"], ["https://service.home.arpa"],
    ["https://127.0.0.1"], ["https://127.1"], ["https://2130706433"], ["https://[::1]"],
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
  await self.onmessage({ data: { type: "activate" } });
  await self.onmessage({ data: { type: "event", event: { abi: "mycelium.event.v0", type: "button_activate", target_id: "go" } } });
  assert.equal(messages[1].type, "error");
  assert.match(messages[1].message, /does not support event delivery/);
});

test("browser worker caps table counts/growth and rejects unbounded tables", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const run = async (bytes) => {
    const messages = [];
    const self = {};
    vm.runInContext(workerSource, vm.createContext({
      self,
      postMessage: (message) => messages.push(message),
      WebAssembly,
      TextDecoder,
      TextEncoder,
      Uint8Array,
      Number,
      Error,
    }));
    await self.onmessage({ data: { type: "init", bytes: bytes.buffer } });
    return messages;
  };

  const bounded = await run(guestWithTables([{ minimum: 1, maximum: 4096 }]));
  assert.equal(bounded.at(-1).type, "started");
  const unbounded = await run(guestWithTables([{ minimum: 1 }]));
  assert.equal(unbounded[0].type, "error");
  assert.match(unbounded[0].message, /declare a non-shared 32-bit maximum/);
  const oversized = await run(guestWithTables([{ minimum: 1, maximum: 4097 }]));
  assert.equal(oversized[0].type, "error");
  assert.match(oversized[0].message, /4096 elements/);
  const tooMany = await run(guestWithTables(Array.from({ length: 5 }, () => ({ minimum: 0, maximum: 1 }))));
  assert.equal(tooMany[0].type, "error");
  assert.match(tooMany[0].message, /Wasm tables exceeds/);
  const outOfOrder = guestWithTables([{ minimum: 1, maximum: 32 }]);
  const tableSection = findSectionOffset(outOfOrder, 4);
  assert.notEqual(tableSection, -1);
  outOfOrder[tableSection] = 2;
  const orderResult = await run(outOfOrder);
  assert.equal(orderResult[0].type, "error");
  assert.match(orderResult[0].message, /duplicated or out of order/);
});

test("browser worker parser survives deterministic fuzz and differentially matches WebAssembly validation", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const baseline = guestWithTables([{ minimum: 1, maximum: 32 }]);
  const sampleCount = Number(process.env.MYCELIUM_WASM_FUZZ_CASES ?? "512");
  const configuredSeed = Number(process.env.MYCELIUM_WASM_FUZZ_SEED ?? "1592594996");
  assert.ok(Number.isInteger(sampleCount) && sampleCount >= 1 && sampleCount <= 100000, "fuzz case count must be 1..100000");
  assert.ok(Number.isInteger(configuredSeed) && configuredSeed > 0 && configuredSeed <= 0xffffffff, "fuzz seed must be a nonzero uint32");
  let seed = configuredSeed >>> 0;
  let shapeAcceptedButEngineRejected = 0;
  let engineRejectedSample;
  const random = () => {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    return seed >>> 0;
  };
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
  for (let sample = 0; sample < sampleCount; sample += 1) {
    let bytes;
    switch (sample % 6) {
      case 0: {
        bytes = baseline.slice();
        const offset = 8 + (random() % (bytes.length - 8));
        bytes[offset] ^= (random() & 0xff) || 1;
        break;
      }
      case 1:
        bytes = baseline.slice(0, random() % baseline.length);
        break;
      case 2: {
        const suffixLength = 1 + (random() % 32);
        bytes = new Uint8Array(baseline.length + suffixLength);
        bytes.set(baseline);
        for (let i = baseline.length; i < bytes.length; i += 1) bytes[i] = random() & 0xff;
        break;
      }
      case 3: {
        bytes = baseline.slice();
        for (let i = 0; i < 1 + (random() % 4); i += 1) bytes[random() % bytes.length] = random() & 0xff;
        break;
      }
      case 4: {
        bytes = new Uint8Array(random() % 513);
        for (let i = 0; i < bytes.length; i += 1) bytes[i] = random() & 0xff;
        break;
      }
      default:
        bytes = baseline.slice();
    }

    messages.length = 0;
    let profileAccepted = true;
    try { context.checkModuleShape(bytes, false); }
    catch { profileAccepted = false; }
    const engineValid = WebAssembly.validate(bytes);
    if (profileAccepted && !engineValid) {
      shapeAcceptedButEngineRejected += 1;
      engineRejectedSample ??= bytes.slice();
    }
  }
  assert.ok(shapeAcceptedButEngineRejected > 0, "fuzz cases must exercise the worker engine-validation fallback");
  messages.length = 0;
  await self.onmessage({ data: { type: "init", bytes: engineRejectedSample.buffer } });
  assert.equal(messages.length, 1, "engine-invalid sample must produce exactly one terminal worker result");
  assert.equal(messages[0].type, "error", "worker must fail closed when its shape scan accepts an engine-invalid sample");
});

test("compiled Rust SDK framebuffer fixture draws and responds to browser-host events when CI supplies it", async (t) => {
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
  await self.onmessage({ data: { type: "activate" } });
  const started = messages.find((message) => message.type === "started");
  assert.ok(started, JSON.stringify(messages));
  assert.equal(started.status, 0);
  assert.equal(started.events, true);
  assert.ok(messages.some((message) => message.type === "log" && message.text === "Rust guest fixture started"));
  assert.ok(messages.some((message) => message.type === "ui" &&
    JSON.parse(message.json).title === "Rust SDK framebuffer fixture" &&
    JSON.parse(message.json).elements.some((element) => element.type === "button" && element.id === "move-right")));
  const initialFrame = messages.find((message) => message.type === "frame");
  assert.deepEqual([initialFrame.width, initialFrame.height, initialFrame.stride], [8, 8, 32]);
  const pixelAt = (frame, x, y) => {
    const offset = (y * frame.width + x) * 4;
    return [...new Uint8Array(frame.rgba).slice(offset, offset + 4)];
  };
  assert.deepEqual(pixelAt(initialFrame, 3, 4), [24, 128, 220, 255]);

  messages.length = 0;
  await self.onmessage({ data: {
    type: "event",
    event: { abi: "mycelium.event.v0", type: "button_activate", target_id: "move-right" },
  } });
  assert.deepEqual(messages.map((message) => message.type), ["frame", "event_done"]);
  assert.deepEqual(pixelAt(messages[0], 4, 4), [24, 128, 220, 255]);
  assert.deepEqual(pixelAt(messages[0], 3, 4), [0, 0, 0, 255]);
});

test("compiled C++ framebuffer fixture draws and responds to browser-host events when CI supplies it", async (t) => {
  const fixturePath = process.env.MYCELIUM_CPP_FIXTURE_WASM;
  if (!fixturePath) {
    t.skip("CI did not supply the compiled C++ framebuffer fixture");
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
  await self.onmessage({ data: { type: "activate" } });
  assert.ok(messages.some((message) => message.type === "started" && message.status === 0 && message.events));
  assert.ok(messages.some((message) => message.type === "ui" && JSON.parse(message.json).title === "C++ framebuffer fixture" &&
    JSON.parse(message.json).elements.some((element) => element.type === "button" && element.id === "move-right")));
  const initialFrame = messages.find((message) => message.type === "frame");
  assert.deepEqual([initialFrame.width, initialFrame.height, initialFrame.stride], [8, 8, 32]);
  const pixelAt = (frame, x, y) => {
    const offset = (y * frame.width + x) * 4;
    return [...new Uint8Array(frame.rgba).slice(offset, offset + 4)];
  };
  assert.deepEqual(pixelAt(initialFrame, 3, 4), [24, 128, 220, 255]);

  messages.length = 0;
  await self.onmessage({ data: {
    type: "event",
    event: { abi: "mycelium.event.v0", type: "button_activate", target_id: "move-right" },
  } });
  assert.deepEqual(messages.map((message) => message.type), ["frame", "event_done"]);
  assert.deepEqual(pixelAt(messages[0], 4, 4), [24, 128, 220, 255]);
  assert.deepEqual(pixelAt(messages[0], 3, 4), [0, 0, 0, 255]);
});

test("compiled C framebuffer fixture draws and responds to browser-host events when CI supplies it", async (t) => {
  const fixturePath = process.env.MYCELIUM_C_FIXTURE_WASM;
  if (!fixturePath) {
    t.skip("CI did not supply the compiled C framebuffer fixture");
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
  await self.onmessage({ data: { type: "activate" } });
  assert.ok(messages.some((message) => message.type === "started" && message.status === 0 && message.events));
  assert.ok(messages.some((message) => message.type === "ui" && JSON.parse(message.json).title === "C framebuffer fixture" &&
    JSON.parse(message.json).elements.some((element) => element.type === "button" && element.id === "move-right")));
  const initialFrame = messages.find((message) => message.type === "frame");
  assert.deepEqual([initialFrame.width, initialFrame.height, initialFrame.stride], [8, 8, 32]);
  const pixelAt = (frame, x, y) => {
    const offset = (y * frame.width + x) * 4;
    return [...new Uint8Array(frame.rgba).slice(offset, offset + 4)];
  };
  assert.deepEqual(pixelAt(initialFrame, 3, 4), [24, 128, 220, 255]);

  messages.length = 0;
  await self.onmessage({ data: {
    type: "event",
    event: { abi: "mycelium.event.v0", type: "button_activate", target_id: "move-right" },
  } });
  assert.deepEqual(messages.map((message) => message.type), ["frame", "event_done"]);
  assert.deepEqual(pixelAt(messages[0], 4, 4), [24, 128, 220, 255]);
  assert.deepEqual(pixelAt(messages[0], 3, 4), [0, 0, 0, 255]);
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
  await self.onmessage({ data: { type: "activate" } });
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
  await offlineSelf.onmessage({ data: { type: "activate" } });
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

test("browser worker refuses loopback, private, link-local, metadata, and local DNS targets before fetch", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const targets = [
    "https://127.0.0.1/", "https://127.1/", "https://2130706433/", "https://0x7f000001/",
    "https://10.0.0.1/", "https://172.16.0.1/", "https://192.168.1.1/", "https://169.254.169.254/",
    "https://[::1]/", "https://[::]/", "https://[fe80::1]/", "https://[fc00::1]/",
    "https://localhost./", "https://service.local./", "https://service.internal/",
    "https://service.lan/", "https://service.home.arpa/", "https://service.corp/",
  ];
  for (const target of targets) {
    const messages = [];
    let fetchCount = 0;
    const self = {};
    vm.runInContext(workerSource, vm.createContext({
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
      fetch: async () => { fetchCount += 1; throw new Error("must not fetch a private destination"); },
    }));
    const url = new URL(target);
    const guest = guestWithNetworkRequest({
      abi: "mycelium.network-request.v0", type: "request", request_id: "blocked-target",
      url: url.href, method: "GET",
    });
    await self.onmessage({ data: { type: "init", bytes: guest.buffer, networkOrigins: [url.origin] } });
    assert.equal(messages.some((message) => message.type === "error" && /outside the granted HTTPS origins/.test(message.message)), true,
      `expected target to fail closed: ${target}`);
    assert.equal(fetchCount, 0, `blocked target must not reach fetch: ${target}`);
  }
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
  assert.deepEqual(messages.map((message) => message.type), ["started"], "startup output stays buffered until host activation");
  await self.onmessage({ data: { type: "activate" } });
  assert.deepEqual(messages.map((message) => message.type), ["started", "log", "ui", "frame"]);
  assert.equal(messages[1].text, "hello");
  assert.equal(JSON.parse(messages[2].json).title, "Worker");
  assert.equal(messages[3].width, 1);
  assert.deepEqual([...new Uint8Array(messages[3].rgba)], [24, 128, 220, 255]);
  assert.equal(messages[0].status, 0);
});

test("failed startup discards guest output and never dispatches queued HTTPS requests", async () => {
  const workerSource = readFileSync(new URL("./worker.js", import.meta.url), "utf8");
  const outputMessages = [];
  const outputSelf = {};
  vm.runInContext(workerSource, vm.createContext({
    self: outputSelf,
    postMessage: (message) => outputMessages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
  }));
  const outputGuest = guestWithHostOutputs(1);
  await outputSelf.onmessage({ data: { type: "init", bytes: outputGuest.buffer } });
  assert.deepEqual(outputMessages.map((message) => message.type), ["started"]);
  assert.equal(outputMessages[0].status, 1);

  const requestMessages = [];
  let fetchCount = 0;
  const requestSelf = {};
  vm.runInContext(workerSource, vm.createContext({
    self: requestSelf,
    postMessage: (message) => requestMessages.push(message),
    WebAssembly,
    TextDecoder,
    TextEncoder,
    Uint8Array,
    Number,
    Error,
    URL,
    fetch: async () => { fetchCount += 1; throw new Error("must not fetch during failed startup"); },
  }));
  const requestGuest = guestWithNetworkRequest(undefined, 1);
  await requestSelf.onmessage({ data: {
    type: "init", bytes: requestGuest.buffer, networkOrigins: ["https://api.example"],
  } });
  assert.deepEqual(requestMessages.map((message) => message.type), ["started"]);
  assert.equal(requestMessages[0].status, 1);
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(fetchCount, 0, "a nonzero mycelium_start cannot trigger queued external requests");
});

test("UI validation bounds safe structured controls and rejects duplicate IDs", () => {
  assert.equal(validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"}]}').elements.length, 1);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"},{"type":"input","id":"go","label":"Name"}]}'), /duplicated/);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"text","text":"<img src=x>" ,"html":true}]}'), /unknown fields/);
});
