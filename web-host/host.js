const MAX_RELEASE_BYTES = 1 * 1024 * 1024;
const MAX_KEY_BYTES = 16 * 1024;
const MAX_WASM_BYTES = 64 * 1024 * 1024;
const MAX_UI_BYTES = 32 * 1024;
const MAX_LOG_BYTES = 8 * 1024;
const CALL_TIMEOUT_MS = 5000;
const GUEST_EVENTS_PER_MINUTE = 120;
const GUEST_EVENT_WINDOW_MS = 60_000;
const VERSION_FLOOR_PREFIX = "mycelium.version-floor.v0:";
let activeLaunchController;
const UTF8 = new TextDecoder("utf-8", { fatal: true });

export function canonicalJson(value) {
  if (value === null || typeof value === "boolean" || typeof value === "string") {
    if (typeof value === "string") assertUnicodeScalars(value);
    return JSON.stringify(value);
  }
  if (typeof value === "number") {
    if (!Number.isSafeInteger(value) || Object.is(value, -0)) {
      throw new Error("signed JSON numbers must be safe canonical integers");
    }
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (typeof value === "object") {
    const keys = Object.keys(value).sort();
    return `{${keys.map((key) => {
      assertUnicodeScalars(key);
      return `${JSON.stringify(key)}:${canonicalJson(value[key])}`;
    }).join(",")}}`;
  }
  throw new Error("unsupported value in signed JSON");
}

function assertUnicodeScalars(value) {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = value.charCodeAt(i + 1);
      if (!(next >= 0xdc00 && next <= 0xdfff)) throw new Error("signed JSON contains an unpaired surrogate");
      i += 1;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      throw new Error("signed JSON contains an unpaired surrogate");
    }
  }
}

function exactKeys(object, required, label, optional = []) {
  if (!object || typeof object !== "object" || Array.isArray(object)) throw new Error(`${label} must be an object`);
  const got = Object.keys(object).sort();
  const requiredSorted = [...required].sort();
  const allowed = new Set([...required, ...optional]);
  if (requiredSorted.some((key) => !Object.hasOwn(object, key)) || got.some((key) => !allowed.has(key))) {
    throw new Error(`${label} has missing or unknown fields`);
  }
}

function expectString(value, label, min, max) {
  if (typeof value !== "string" || value.length < min || value.length > max || new TextEncoder().encode(value).length > max) {
    throw new Error(`${label} is invalid`);
  }
  assertUnicodeScalars(value);
  return value;
}

export function rejectDuplicateJsonKeys(text) {
  let offset = 0;
  const isWhitespace = (char) => char === " " || char === "\t" || char === "\n" || char === "\r";
  const whitespace = () => { while (isWhitespace(text[offset])) offset += 1; };
  const stringToken = () => {
    const start = offset;
    if (text[offset++] !== '"') throw new Error("invalid JSON string");
    while (offset < text.length) {
      const char = text[offset++];
      if (char === '"') return JSON.parse(text.slice(start, offset));
      if (char === "\\") offset += 1;
      if (offset > text.length) break;
    }
    throw new Error("invalid JSON string");
  };
  const value = (depth) => {
    if (depth > 128) throw new Error("JSON nesting exceeds the browser-host limit");
    whitespace();
    if (text[offset] === "{") {
      offset += 1;
      whitespace();
      const keys = new Set();
      if (text[offset] === "}") { offset += 1; return; }
      for (;;) {
        whitespace();
        const key = stringToken();
        if (keys.has(key)) throw new Error("JSON object contains a duplicate field");
        keys.add(key);
        whitespace();
        if (text[offset++] !== ":") throw new Error("invalid JSON object");
        value(depth + 1);
        whitespace();
        const next = text[offset++];
        if (next === "}") return;
        if (next !== ",") throw new Error("invalid JSON object");
      }
    }
    if (text[offset] === "[") {
      offset += 1;
      whitespace();
      if (text[offset] === "]") { offset += 1; return; }
      for (;;) {
        value(depth + 1);
        whitespace();
        const next = text[offset++];
        if (next === "]") return;
        if (next !== ",") throw new Error("invalid JSON array");
      }
    }
    if (text[offset] === '"') { stringToken(); return; }
    const start = offset;
    while (offset < text.length && !isWhitespace(text[offset]) && !",}]".includes(text[offset])) offset += 1;
    if (offset === start) throw new Error("invalid JSON value");
  };
  value(0);
  whitespace();
  if (offset !== text.length) throw new Error("trailing data after JSON value");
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

function validHex(value, length) {
  return typeof value === "string" && value.length === length && /^[0-9a-f]+$/.test(value);
}

export function validateRelease(release, publisher, pin) {
  exactKeys(release, ["payload", "release_hash", "signature"], "release");
  exactKeys(release.payload, ["format", "app", "abi", "target", "artifact", "capabilities"], "release payload", ["origins"]);
  exactKeys(release.payload.app, ["id", "name", "version"], "app identity");
  exactKeys(release.payload.artifact, ["path", "media_type", "size", "sha256"], "artifact descriptor");
  exactKeys(release.signature, ["algorithm", "key_id", "value"], "signature");
  exactKeys(publisher, ["format", "key_id", "algorithm", "public_key"], "publisher key");

  const payload = release.payload;
  if (payload.format !== "mycelium.release.v0" || payload.abi !== "mycelium.host.v0" || payload.target !== "wasm32-unknown-unknown") {
    throw new Error("unsupported release format, ABI, or target");
  }
  const appId = expectString(payload.app.id, "app ID", 3, 128);
  if (!/^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(appId)) throw new Error("app ID must be publisher-qualified lowercase ASCII");
  const appName = expectString(payload.app.name, "app name", 1, 120);
  const appVersion = expectString(payload.app.version, "app version", 1, 64);
  if (!appName.trim() || !appVersion.trim()) throw new Error("app name and version may not be blank");
  const path = expectString(payload.artifact.path, "artifact path", 1, 240);
  if (path.startsWith("/") || path.endsWith("/") || path.includes("\\") || path.includes(":") ||
      !/^[A-Za-z0-9._~/-]+$/.test(path) || path.split("/").some((part) => !part || part === "." || part === "..")) {
    throw new Error("artifact path must be a safe relative path");
  }
  if (payload.artifact.media_type !== "application/wasm" || !Number.isSafeInteger(payload.artifact.size) ||
      payload.artifact.size < 1 || payload.artifact.size > MAX_WASM_BYTES || !validHex(payload.artifact.sha256, 64)) {
    throw new Error("artifact descriptor is invalid or over the size limit");
  }
  if (!Array.isArray(payload.capabilities) || payload.capabilities.length > 64) throw new Error("capability manifest is invalid");
  const networkOrigins = [];
  for (const capability of payload.capabilities) {
    if (!capability || typeof capability !== "object" || Array.isArray(capability)) throw new Error("capability request is invalid");
    if (capability.type === "network_egress") {
      exactKeys(capability, ["type", "origins"], "network capability");
      if (!Array.isArray(capability.origins) || capability.origins.length < 1 || capability.origins.length > 64) {
        throw new Error("network capability must list 1–64 exact HTTPS origins");
      }
      for (const value of capability.origins) {
        let parsed;
        try { parsed = new URL(value); } catch { throw new Error("network capability origin is invalid"); }
        if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password || parsed.pathname !== "/" ||
            parsed.search || parsed.hash || parsed.origin !== value || isLocalOrIpHost(parsed.hostname) || networkOrigins.includes(value)) {
          throw new Error("network capability origins must be unique canonical public HTTPS origins");
        }
        networkOrigins.push(value);
      }
    } else {
      throw new Error("this web-host profile denies local storage and unknown capabilities");
    }
  }
  if (payload.origins !== undefined) {
    if (!Array.isArray(payload.origins) || payload.origins.length < 1 || payload.origins.length > 16) {
      throw new Error("signed release origins must contain 1–16 HTTPS directory URLs");
    }
    const seenOrigins = new Set();
    for (const value of payload.origins) {
      if (typeof value !== "string") throw new Error("signed release origin is invalid");
      let parsed;
      try { parsed = new URL(value); } catch { throw new Error("signed release origin is invalid"); }
      if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password ||
          parsed.search || parsed.hash || !parsed.pathname.endsWith("/") || parsed.href !== value || seenOrigins.has(value)) {
        throw new Error("signed release origins must be unique canonical HTTPS directory URLs");
      }
      seenOrigins.add(value);
    }
  }

  if (release.signature.algorithm !== "Ed25519" || !validHex(release.signature.value, 128) ||
      !validHex(release.release_hash, 64) || !validHex(release.signature.key_id, 64)) {
    throw new Error("release signature fields are invalid");
  }
  if (publisher.format !== "mycelium.publisher-key.v0" || publisher.algorithm !== "Ed25519" ||
      !validHex(publisher.public_key, 64) || !validHex(publisher.key_id, 64) ||
      publisher.key_id !== release.signature.key_id) {
    throw new Error("publisher key does not match the signed release");
  }
  if (!pin || pin.appId !== appId || pin.keyId !== publisher.key_id) {
    throw new Error("release does not match the independently supplied app/key pin");
  }
  return { appId, artifactPath: path, networkOrigins };
}

export function compareSemver(left, right) {
  const parse = (value) => {
    if (typeof value !== "string") throw new Error("release version must be canonical SemVer for rollback checks");
    const match = /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/.exec(value);
    if (!match) throw new Error("release version must be canonical SemVer for rollback checks");
    const numbers = match.slice(1, 4).map(Number);
    if (numbers.some((part) => !Number.isSafeInteger(part))) throw new Error("release version exceeds the rollback checker range");
    const prerelease = match[4]?.split(".") ?? [];
    if (prerelease.some((part) => /^0[0-9]+$/.test(part))) throw new Error("release version has a noncanonical numeric prerelease identifier");
    return { numbers, prerelease };
  };
  const a = parse(left);
  const b = parse(right);
  for (let index = 0; index < 3; index += 1) if (a.numbers[index] !== b.numbers[index]) return a.numbers[index] < b.numbers[index] ? -1 : 1;
  if (a.prerelease.length === 0 || b.prerelease.length === 0) {
    return a.prerelease.length === b.prerelease.length ? 0 : a.prerelease.length === 0 ? 1 : -1;
  }
  for (let index = 0; index < Math.max(a.prerelease.length, b.prerelease.length); index += 1) {
    if (a.prerelease[index] === undefined || b.prerelease[index] === undefined) {
      return a.prerelease[index] === b.prerelease[index] ? 0 : a.prerelease[index] === undefined ? -1 : 1;
    }
    const leftNumeric = /^(0|[1-9][0-9]*)$/.test(a.prerelease[index]);
    const rightNumeric = /^(0|[1-9][0-9]*)$/.test(b.prerelease[index]);
    if (leftNumeric && rightNumeric) {
      const leftNumber = BigInt(a.prerelease[index]);
      const rightNumber = BigInt(b.prerelease[index]);
      if (leftNumber !== rightNumber) return leftNumber < rightNumber ? -1 : 1;
    } else if (leftNumeric !== rightNumeric) return leftNumeric ? -1 : 1;
    else if (a.prerelease[index] !== b.prerelease[index]) return a.prerelease[index] < b.prerelease[index] ? -1 : 1;
  }
  return 0;
}

export function admitGuestEvent(timestamps, now) {
  while (timestamps.length > 0 && now - timestamps[0] >= GUEST_EVENT_WINDOW_MS) timestamps.shift();
  if (timestamps.length >= GUEST_EVENTS_PER_MINUTE) return false;
  timestamps.push(now);
  return true;
}

function checkVersionFloor(release) {
  const appId = release.payload.app.id;
  const candidate = release.payload.app.version;
  compareSemver(candidate, candidate);
  const key = `${VERSION_FLOOR_PREFIX}${appId}`;
  let accepted;
  try { accepted = localStorage.getItem(key); }
  catch { throw new Error("browser version rollback state is unavailable; release was not started"); }
  if (accepted && compareSemver(candidate, accepted) < 0) {
    throw new Error(`stale release rejected: ${candidate} is older than this browser's accepted ${accepted}`);
  }
  return { key, candidate };
}

function saveVersionFloor(floor) {
  try { localStorage.setItem(floor.key, floor.candidate); }
  catch { throw new Error("browser could not persist the accepted version floor; release stopped"); }
}

export function assertSelectedReleaseOrigin(release, selectedOrigin) {
  const canonicalSelected = new URL(selectedOrigin).href;
  if (release.payload.origins && !release.payload.origins.includes(canonicalSelected)) {
    throw new Error("selected release origin is not authorized by the signed descriptor");
  }
}

export async function verifySignedRelease(release, publisher, pin) {
  const validated = validateRelease(release, publisher, pin);
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) throw new Error("WebCrypto is unavailable");
  const rawKey = hexBytes(publisher.public_key);
  const keyId = new Uint8Array(await subtle.digest("SHA-256", rawKey));
  if ([...keyId].map((byte) => byte.toString(16).padStart(2, "0")).join("") !== publisher.key_id) {
    throw new Error("publisher key fingerprint is inconsistent");
  }
  const payloadCanonical = new TextEncoder().encode(canonicalJson(release.payload));
  const payloadHash = new Uint8Array(await subtle.digest("SHA-256", payloadCanonical));
  const payloadHashHex = [...payloadHash].map((byte) => byte.toString(16).padStart(2, "0")).join("");
  if (payloadHashHex !== release.release_hash) throw new Error("release digest does not match canonical payload");
  let cryptoKey;
  try { cryptoKey = await subtle.importKey("raw", rawKey, { name: "Ed25519" }, false, ["verify"]); }
  catch { throw new Error("this browser does not provide WebCrypto Ed25519 support"); }
  const validSignature = await subtle.verify(
    { name: "Ed25519" }, cryptoKey, hexBytes(release.signature.value), payloadCanonical,
  );
  if (!validSignature) throw new Error("release signature is invalid");
  return validated;
}

async function readBounded(response, limit, label) {
  if (!response.ok || response.status !== 200) throw new Error(`${label} returned HTTP ${response.status}`);
  const declared = response.headers.get("Content-Length");
  if (declared !== null && (!/^\d+$/.test(declared) || Number(declared) > limit)) throw new Error(`${label} exceeds its size limit`);
  if (!response.body) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.byteLength > limit) throw new Error(`${label} exceeds its size limit`);
    return bytes;
  }
  const reader = response.body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > limit) {
      await reader.cancel();
      throw new Error(`${label} exceeds its size limit`);
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength; }
  return bytes;
}

async function fetchBytes(url, limit, label, signal) {
  const response = await fetch(url, {
    method: "GET", mode: "cors", credentials: "omit", redirect: "error", cache: "no-store",
    referrerPolicy: "no-referrer", signal,
  });
  return readBounded(response, limit, label);
}

function hexBytes(hex) {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i += 1) bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}

async function verifyAndLoad(originText, pin, signal, beforeArtifact = () => undefined) {
  const origin = new URL(originText);
  if (origin.protocol !== "https:" || origin.username || origin.password || origin.search || origin.hash) {
    throw new Error("release origin must be an HTTPS directory URL without credentials, query, or fragment");
  }
  if (!origin.pathname.endsWith("/")) origin.pathname += "/";
  const releaseBytes = await fetchBytes(new URL("release.json", origin), MAX_RELEASE_BYTES, "release descriptor", signal);
  const keyBytes = await fetchBytes(new URL("publisher.public.json", origin), MAX_KEY_BYTES, "publisher key", signal);
  let release;
  let publisher;
  try {
    const releaseText = UTF8.decode(releaseBytes);
    const keyText = UTF8.decode(keyBytes);
    rejectDuplicateJsonKeys(releaseText);
    rejectDuplicateJsonKeys(keyText);
    release = JSON.parse(releaseText);
    publisher = JSON.parse(keyText);
  } catch (error) { throw new Error(`invalid release JSON: ${error.message}`); }
  const { artifactPath, networkOrigins } = await verifySignedRelease(release, publisher, pin);
  assertSelectedReleaseOrigin(release, origin.href);
  const launchAuthorization = await beforeArtifact(release, networkOrigins);

  const artifactUrl = new URL(artifactPath.split("/").map(encodeURIComponent).join("/"), origin);
  if (artifactUrl.origin !== origin.origin || !artifactUrl.pathname.startsWith(origin.pathname)) {
    throw new Error("artifact URL escaped the selected release origin");
  }
  const artifact = await fetchBytes(artifactUrl, MAX_WASM_BYTES, "Wasm artifact", signal);
  await verifyArtifactCommitment(release, artifact);
  return { release, artifact, networkOrigins, launchAuthorization };
}

export async function verifyArtifactCommitment(release, artifact) {
  if (artifact.byteLength !== release.payload.artifact.size) {
    throw new Error("artifact size does not match signed descriptor");
  }
  const artifactHash = new Uint8Array(await crypto.subtle.digest("SHA-256", artifact));
  const artifactHashHex = [...artifactHash].map((byte) => byte.toString(16).padStart(2, "0")).join("");
  if (artifactHashHex !== release.payload.artifact.sha256) {
    throw new Error("artifact digest does not match signed descriptor");
  }
}

export function sectionHasStartSection(wasm) {
  if (wasm.length < 8 || wasm[0] !== 0 || wasm[1] !== 0x61 || wasm[2] !== 0x73 || wasm[3] !== 0x6d) {
    throw new Error("artifact is not a Wasm module");
  }
  let offset = 8;
  while (offset < wasm.length) {
    const id = wasm[offset++];
    let length = 0;
    let shift = 0;
    for (let index = 0; index < 5; index += 1) {
      if (offset >= wasm.length) throw new Error("truncated Wasm section length");
      const byte = wasm[offset++];
      if (index === 4 && (byte & 0xf0) !== 0) throw new Error("invalid Wasm section length");
      length |= (byte & 0x7f) << shift;
      if ((byte & 0x80) === 0) break;
      shift += 7;
      if (index === 4) throw new Error("invalid Wasm section length");
    }
    const end = offset + (length >>> 0);
    if (end > wasm.length || end < offset) throw new Error("Wasm section extends beyond the artifact");
    if (id === 8) return true;
    offset = end;
  }
  return false;
}

function setStatus(message, kind = "") {
  const status = document.querySelector("#status");
  status.textContent = message;
  status.dataset.kind = kind;
}

export function validateUi(json) {
  if (new TextEncoder().encode(json).length > MAX_UI_BYTES) throw new Error("guest UI output exceeds the size limit");
  rejectDuplicateJsonKeys(json);
  const ui = JSON.parse(json);
  exactKeys(ui, ["abi", "title", "elements"], "UI envelope");
  if (ui.abi !== "mycelium.ui.v0") throw new Error("unsupported UI ABI");
  expectString(ui.title, "UI title", 1, 120);
  if (!Array.isArray(ui.elements) || ui.elements.length > 48) throw new Error("UI element list is invalid or too large");
  const ids = new Set();
  for (const item of ui.elements) {
    if (!item || typeof item !== "object" || Array.isArray(item)) throw new Error("UI element must be an object");
    if (item.type === "text") {
      exactKeys(item, ["type", "text"], "text element");
      expectString(item.text, "text element", 0, 4096);
    } else if (item.type === "button") {
      exactKeys(item, ["type", "id", "label", ...(Object.hasOwn(item, "disabled") ? ["disabled"] : [])], "button element");
      checkUiId(item.id, ids);
      expectString(item.label, "button label", 1, 256);
      if (item.disabled !== undefined && typeof item.disabled !== "boolean") throw new Error("button disabled flag is invalid");
    } else if (item.type === "input") {
      const allowed = ["type", "id", "label", "input_type", "value", "placeholder", "required", "max_length"];
      if (Object.keys(item).some((key) => !allowed.includes(key))) throw new Error("input element has unknown fields");
      for (const key of ["type", "id", "label"]) if (!Object.hasOwn(item, key)) throw new Error("input element is missing a required field");
      checkUiId(item.id, ids);
      expectString(item.label, "input label", 1, 256);
      if (item.input_type !== undefined && !["text", "email", "number"].includes(item.input_type)) throw new Error("input type is unsupported");
      if (item.value !== undefined) expectString(item.value, "input value", 0, 4096);
      if (item.placeholder !== undefined) expectString(item.placeholder, "input placeholder", 0, 256);
      if (item.required !== undefined && typeof item.required !== "boolean") throw new Error("input required flag is invalid");
      if (item.max_length !== undefined && (!Number.isInteger(item.max_length) || item.max_length < 1 || item.max_length > 4096)) throw new Error("input max_length is invalid");
    } else throw new Error("unsupported UI element type");
  }
  return ui;
}

function checkUiId(id, ids) {
  expectString(id, "UI element ID", 1, 64);
  if (!/^[A-Za-z][A-Za-z0-9_-]*$/.test(id) || ids.has(id)) throw new Error("UI element ID is invalid or duplicated");
  ids.add(id);
}

function renderUi(ui, sendEvent) {
  const app = document.querySelector("#app");
  const root = document.querySelector("#app-ui");
  const title = document.querySelector("#app-title");
  title.textContent = ui.title;
  root.replaceChildren();
  const active = new Map();
  for (const item of ui.elements) {
    if (item.type === "text") {
      const paragraph = document.createElement("p");
      paragraph.textContent = item.text;
      root.append(paragraph);
    } else if (item.type === "button") {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = item.label;
      button.disabled = item.disabled ?? false;
      button.addEventListener("click", () => sendEvent({ abi: "mycelium.event.v0", type: "button_activate", target_id: item.id }));
      root.append(button);
      active.set(item.id, { type: "button", disabled: button.disabled });
    } else {
      const label = document.createElement("label");
      label.append(document.createTextNode(item.label));
      const input = document.createElement("input");
      input.type = item.input_type ?? "text";
      input.value = item.value ?? "";
      input.placeholder = item.placeholder ?? "";
      input.required = item.required ?? false;
      input.maxLength = item.max_length ?? 4096;
      input.addEventListener("change", () => sendEvent({ abi: "mycelium.event.v0", type: "input_change", target_id: item.id, value: input.value }));
      label.append(input);
      root.append(label);
      active.set(item.id, { type: "input" });
    }
  }
  app.hidden = false;
  return active;
}

function renderFrame(message) {
  const canvas = document.querySelector("#app-frame");
  const context = canvas.getContext("2d", { alpha: false });
  const { width, height, stride, rgba } = message;
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1 || width > 4096 || height > 4096 ||
      stride < width * 4 || stride * height > 16 * 1024 * 1024 || rgba.byteLength !== stride * height) {
    throw new Error("frame output is invalid or exceeds the web-host limit");
  }
  canvas.width = width;
  canvas.height = height;
  const pixels = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y += 1) pixels.set(new Uint8ClampedArray(rgba, y * stride, width * 4), y * width * 4);
  context.putImageData(new ImageData(pixels, width, height), 0, 0);
  canvas.hidden = false;
}

function requestNetworkConsent(app, origins) {
  const dialog = document.querySelector("#network-consent");
  const description = document.querySelector("#network-consent-description");
  const list = document.querySelector("#network-consent-origins");
  if (!dialog || typeof dialog.showModal !== "function") return Promise.resolve(false);
  description.textContent = `${app.name} (${app.id}) requests HTTPS access to these signed origins. Consent applies only to this launch.`;
  list.replaceChildren(...origins.map((origin) => {
    const item = document.createElement("li");
    item.textContent = origin;
    return item;
  }));
  dialog.returnValue = "deny";
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      const granted = dialog.returnValue === "allow";
      // This prompt opens after asynchronous descriptor/key fetches, so the
      // browser's implicit dialog focus restoration may target <body>. Restore
      // keyboard focus deliberately to the launch control on either decision.
      // Let the browser finish its native dialog focus-restoration step first;
      // it may otherwise overwrite this focus() call with <body>.
      setTimeout(() => {
        document.querySelector("#launch")?.focus();
        resolve(granted);
      }, 0);
    }, { once: true });
    dialog.showModal();
  });
}

async function launch(origin, pin, signal) {
  if (typeof Worker === "undefined" || !globalThis.crypto?.subtle) throw new Error("this browser lacks required Worker or WebCrypto support");
  const closeConsentOnAbort = () => {
    const dialog = document.querySelector("#network-consent");
    if (dialog?.open) { dialog.returnValue = "deny"; dialog.close(); }
  };
  signal.addEventListener("abort", closeConsentOnAbort, { once: true });
  const timeout = setTimeout(() => activeLaunchController?.abort(), 30_000);
  let verified;
  try {
    verified = await verifyAndLoad(origin, pin, signal, async (release, networkOrigins) => {
      const floor = checkVersionFloor(release);
      if (networkOrigins.length > 0) {
        const granted = await requestNetworkConsent(release.payload.app, networkOrigins);
        if (signal.aborted) throw new Error("release transfer interrupted; guest was not started");
        if (!granted) throw new Error("network capability was not granted; app launch cancelled");
      }
      if (signal.aborted) throw new Error("release transfer interrupted; guest was not started");
      return floor;
    });
  }
  catch (error) {
    if (signal.aborted) throw new Error("release transfer interrupted or timed out; guest was not started");
    throw error;
  } finally {
    clearTimeout(timeout);
    signal.removeEventListener("abort", closeConsentOnAbort);
  }
  const versionFloor = verified.launchAuthorization;
  document.querySelector("#cancel-launch").hidden = true;
  if (sectionHasStartSection(verified.artifact)) throw new Error("ABI v0 modules must not contain an implicit Wasm start section");
  setStatus(`Verified ${verified.release.payload.app.id}@${verified.release.payload.app.version}; loading guest locally…`);
  const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module", name: "mycelium-guest" });
  window.currentGuestWorker = worker;
  let activeUi = new Map();
  let eventsEnabled = false;
  let guestCallInFlight = false;
  const guestEventTimes = [];
  let callTimer;
  const armCallTimeout = () => {
    clearTimeout(callTimer);
    callTimer = setTimeout(() => {
      worker.terminate();
      setStatus("Guest exceeded the 5-second per-call wall-time limit; its worker was terminated.", "error");
    }, CALL_TIMEOUT_MS);
  };
  const sendEvent = (event) => {
    const target = activeUi.get(event.target_id);
    if (!eventsEnabled || !target || (event.type === "button_activate" && (target.type !== "button" || target.disabled)) ||
        (event.type === "input_change" && target.type !== "input")) {
      setStatus("This event is unavailable or does not match the current guest UI.", "error");
      return;
    }
    if (guestCallInFlight) {
      setStatus("Guest is still processing an event; additional input was not queued.", "error");
      return;
    }
    if (!admitGuestEvent(guestEventTimes, performance.now())) {
      setStatus("Guest event rate limit reached; input is paused for this launch.", "error");
      return;
    }
    guestCallInFlight = true;
    armCallTimeout();
    worker.postMessage({ type: "event", event });
  };
  worker.onmessage = (event) => {
    const message = event.data;
    if (message.type === "started" || message.type === "event_done") {
      clearTimeout(callTimer);
      if (message.type === "event_done") guestCallInFlight = false;
      if (message.type === "started" && message.status !== 0) {
        worker.terminate();
        setStatus(`Guest startup failed with status ${message.status}.`, "error");
        return;
      }
      if (message.type === "started") {
        try { saveVersionFloor(versionFloor); }
        catch (error) {
          worker.terminate();
          setStatus(error.message, "error");
          return;
        }
        eventsEnabled = message.events === true;
        worker.postMessage({ type: "activate" });
        setStatus(`Running ${verified.release.payload.app.id}@${verified.release.payload.app.version} locally; no persistent app cache was created${eventsEnabled ? "" : "; guest events are unavailable"}.`, "success");
      }
    } else if (message.type === "ui") {
      try { activeUi = renderUi(validateUi(message.json), sendEvent); }
      catch (error) { worker.terminate(); setStatus(error.message, "error"); }
    } else if (message.type === "frame") {
      try { renderFrame(message); }
      catch (error) { worker.terminate(); setStatus(error.message, "error"); }
    } else if (message.type === "network_callback_start") {
      guestCallInFlight = true;
      armCallTimeout();
    } else if (message.type === "network_complete") {
      guestCallInFlight = false;
      clearTimeout(callTimer);
      console.info("Mycelium HTTPS request completed with status:", message.status);
    } else if (message.type === "log") {
      console.info("Mycelium guest:", message.text);
    } else if (message.type === "error") {
      clearTimeout(callTimer);
      guestCallInFlight = false;
      worker.terminate();
      setStatus(message.message, "error");
    }
  };
  worker.onerror = () => { clearTimeout(callTimer); guestCallInFlight = false; setStatus("Guest worker failed; it has been stopped.", "error"); };
  worker.onmessageerror = () => { clearTimeout(callTimer); guestCallInFlight = false; worker.terminate(); setStatus("Guest worker sent an unreadable message.", "error"); };
  const guestBytes = verified.artifact;
  worker.postMessage({ type: "init", bytes: guestBytes.buffer, networkOrigins: verified.networkOrigins }, [guestBytes.buffer]);
  armCallTimeout();
  return worker;
}

function initPage() {
  const cancelButton = document.querySelector("#cancel-launch");
  cancelButton.addEventListener("click", () => {
    activeLaunchController?.abort();
    const dialog = document.querySelector("#network-consent");
    if (dialog?.open) { dialog.returnValue = "deny"; dialog.close(); }
  });
  const params = new URLSearchParams(location.search);
  for (const [id, param] of [["origin", "origin"], ["app-id", "appId"], ["key-id", "keyId"]]) {
    const value = params.get(param);
    if (value) document.getElementById(id).value = value;
  }
  document.querySelector("#launch-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    window.currentGuestWorker?.terminate();
    window.currentGuestWorker = undefined;
    const button = document.querySelector("#launch");
    const cancelButton = document.querySelector("#cancel-launch");
    button.disabled = true;
    cancelButton.hidden = false;
    activeLaunchController = new AbortController();
    document.querySelector("#app").hidden = true;
    setStatus("Fetching and verifying signed release…");
    try {
      const appId = document.querySelector("#app-id").value.trim();
      const keyId = document.querySelector("#key-id").value.trim();
      if (!/^[a-z0-9][a-z0-9._-]*$/.test(appId) || !validHex(keyId, 64)) throw new Error("trusted app ID or key fingerprint is malformed");
      await launch(document.querySelector("#origin").value.trim(), { appId, keyId }, activeLaunchController.signal);
    } catch (error) {
      setStatus(error.message || "Release could not be verified or launched.", "error");
    } finally {
      button.disabled = false;
      cancelButton.hidden = true;
      activeLaunchController = undefined;
    }
  });
}

if (typeof document !== "undefined") initPage();
