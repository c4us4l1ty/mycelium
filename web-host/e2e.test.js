import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { generateKeyPairSync, createHash, sign } from "node:crypto";
import { createServer } from "node:https";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, extname } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { canonicalJson } from "./host.js";

const root = fileURLToPath(new URL(".", import.meta.url));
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
const wasmName = (name) => {
  const bytes = [...new TextEncoder().encode(name)];
  return [...u32(bytes.length), ...bytes];
};

function networkGuest(apiOrigin) {
  const request = JSON.stringify({
    abi: "mycelium.network-request.v0",
    type: "request",
    request_id: "login-1",
    url: `${apiOrigin}/login`,
    method: "POST",
    body: JSON.stringify({ email: "phase3@example.test", password: "test-only-password" }),
  });
  const requestBytes = [...new TextEncoder().encode(request)];
  const types = [6,
    0x60, 2, 0x7f, 0x7f, 1, 0x7f, // network_request: (ptr,len) -> i32
    0x60, 2, 0x7f, 0x7f, 0, // log: (ptr,len) -> ()
    0x60, 0, 1, 0x7f, // start: () -> i32
    0x60, 2, 0x7f, 0x7f, 0, // event: (ptr,len) -> ()
    0x60, 1, 0x7f, 1, 0x7f, // alloc: (len) -> ptr
    0x60, 2, 0x7f, 0x7f, 0, // dealloc: (ptr,len) -> ()
  ];
  const imports = [2,
    ...wasmName("mycelium_host_v0"), ...wasmName("network_request"), 0, 0,
    ...wasmName("mycelium_host_v0"), ...wasmName("log"), 0, 1,
  ];
  const exports = [5,
    ...wasmName("memory"), 2, 0,
    ...wasmName("mycelium_start"), 0, 2,
    ...wasmName("mycelium_event"), 0, 3,
    ...wasmName("mycelium_alloc"), 0, 4,
    ...wasmName("mycelium_dealloc"), 0, 5,
  ];
  const bodies = [
    [0, 0x41, ...s32(64), 0x41, ...s32(requestBytes.length), 0x10, 0, 0x0b],
    [0, 0x20, 0, 0x20, 1, 0x10, 1, 0x0b],
    [0, 0x41, ...s32(256), 0x0b],
    [0, 0x0b],
  ];
  const code = [bodies.length, ...bodies.flatMap((body) => [...u32(body.length), ...body])];
  const data = [1, 0, 0x41, ...s32(64), 0x0b, ...u32(requestBytes.length), ...requestBytes];
  const wasm = new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0,
    ...wasmSection(1, types),
    ...wasmSection(2, imports),
    ...wasmSection(3, [4, 2, 3, 4, 5]),
    ...wasmSection(5, [1, 1, 1, 0x80, 2]),
    ...wasmSection(7, exports),
    ...wasmSection(10, code),
    ...wasmSection(11, data),
  ]);
  assert.equal(WebAssembly.validate(wasm), true, "E2E fixture must be valid Wasm");
  return wasm;
}

function listen(server) {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      server.removeListener("error", reject);
      resolve(server.address().port);
    });
  });
}

function close(server) {
  return new Promise((resolve) => server.close(() => resolve()));
}

function send(response, status, body, headers = {}) {
  const bytes = Buffer.isBuffer(body) ? body : Buffer.from(body);
  response.writeHead(status, { "Content-Length": bytes.length, ...headers });
  response.end(bytes);
}

async function waitUntil(predicate, timeout = 15_000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (await predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error("condition was not met before the browser E2E timeout");
}

function corsHeaders(hostOrigin) {
  return {
    "Access-Control-Allow-Origin": hostOrigin,
    "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
    "Access-Control-Allow-Headers": "content-type, authorization",
    "Access-Control-Max-Age": "0",
    Vary: "Origin",
  };
}

test("real browser: launcher and website embed verify, load, and use scoped HTTPS; outage fails closed", { timeout: 120_000 }, async () => {
  const temp = mkdtempSync(join(tmpdir(), "mycelium-browser-e2e-"));
  const keyPath = join(temp, "key.pem");
  const certPath = join(temp, "cert.pem");
  execFileSync("openssl", [
    "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", keyPath,
    "-out", certPath, "-days", "1", "-subj", "/CN=runtime.test",
    "-addext", "subjectAltName=DNS:runtime.test,DNS:publisher.test,DNS:api.test",
  ], { stdio: "ignore" });
  const tls = { key: readFileSync(keyPath), cert: readFileSync(certPath) };
  const hostRequests = [];
  const publisherRequests = [];
  const publisherTransfers = [];
  const backendRequests = [];
  let hostOrigin;
  let appOrigin;
  let apiOrigin;
  let releaseEnvelope;
  let publisherRecord;
  let artifact;
  let failRelease = false;

  const hostServer = createServer(tls, (request, response) => {
    const pathname = new URL(request.url, "https://runtime.test").pathname;
    hostRequests.push(pathname);
    const relative = pathname === "/" ? "index.html" : pathname.replace(/^\//, "");
    const file = join(root, relative);
    if (!file.startsWith(root) || !["index.html", "launcher.html", "host.js", "worker.js", "host.css", "launcher.js"].includes(relative)) {
      send(response, 404, "not found");
      return;
    }
    const type = extname(file) === ".js" ? "text/javascript" : extname(file) === ".css" ? "text/css" : "text/html";
    send(response, 200, readFileSync(file), { "Content-Type": `${type}; charset=utf-8` });
  });
  const hostPort = await listen(hostServer);
  hostOrigin = `https://runtime.test:${hostPort}`;

  const publisherServer = createServer(tls, async (request, response) => {
    const url = new URL(request.url, "https://publisher.test");
    const cors = corsHeaders(hostOrigin);
    if (request.method === "OPTIONS") {
      send(response, 204, "", cors);
      return;
    }
    publisherRequests.push(url.pathname);
    if (failRelease && url.pathname.endsWith("/release.json")) {
      send(response, 503, "publisher unavailable", cors);
    } else if (url.pathname.endsWith("/release.json")) {
      const bytes = Buffer.from(JSON.stringify(releaseEnvelope));
      publisherTransfers.push({ path: url.pathname, size: bytes.byteLength });
      send(response, 200, bytes, { ...cors, "Content-Type": "application/json" });
    } else if (url.pathname.endsWith("/publisher.public.json")) {
      const bytes = Buffer.from(JSON.stringify(publisherRecord));
      publisherTransfers.push({ path: url.pathname, size: bytes.byteLength });
      send(response, 200, bytes, { ...cors, "Content-Type": "application/json" });
    } else if (url.pathname.endsWith("/app.wasm")) {
      publisherTransfers.push({ path: url.pathname, size: artifact.byteLength });
      send(response, 200, artifact, { ...cors, "Content-Type": "application/wasm" });
    } else if (url.pathname === "/embed") {
      const query = new URLSearchParams({ origin: appOrigin, appId: "studio.phase3.demo", keyId: publisherRecord.key_id });
      const iframeQuery = query.toString().replaceAll("&", "&amp;");
      send(response, 200,
        `<!doctype html><title>Developer site</title><h1>Demo page</h1><iframe title="Mycelium app" src="${hostOrigin}/index.html?${iframeQuery}" sandbox="allow-scripts allow-same-origin allow-forms" referrerpolicy="no-referrer"></iframe>`,
        { "Content-Type": "text/html; charset=utf-8" });
    } else {
      send(response, 404, "not found", cors);
    }
  });
  const publisherPort = await listen(publisherServer);
  appOrigin = `https://publisher.test:${publisherPort}/apps/demo/`;

  const apiServer = createServer(tls, async (request, response) => {
    const cors = corsHeaders(hostOrigin);
    if (request.method === "OPTIONS") {
      send(response, 204, "", cors);
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks).toString("utf8");
    backendRequests.push({ method: request.method, url: request.url, headers: request.headers, body });
    send(response, 200, JSON.stringify({ authenticated: true, token: "fixture-session-token" }), {
      ...cors,
      "Content-Type": "application/json",
    });
  });
  const apiPort = await listen(apiServer);
  apiOrigin = `https://api.test:${apiPort}`;

  artifact = networkGuest(apiOrigin);
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const rawPublicKey = publicKey.export({ type: "spki", format: "der" }).subarray(-32);
  const keyId = createHash("sha256").update(rawPublicKey).digest("hex");
  publisherRecord = {
    format: "mycelium.publisher-key.v0",
    key_id: keyId,
    algorithm: "Ed25519",
    public_key: rawPublicKey.toString("hex"),
  };
  const payload = {
    format: "mycelium.release.v0",
    app: { id: "studio.phase3.demo", name: "Phase 3 Test Fixture", version: "0.1.0" },
    abi: "mycelium.host.v0",
    target: "wasm32-unknown-unknown",
    artifact: {
      path: "app.wasm",
      media_type: "application/wasm",
      size: artifact.length,
      sha256: createHash("sha256").update(artifact).digest("hex"),
    },
    capabilities: [{ type: "network_egress", origins: [apiOrigin] }],
    origins: [appOrigin],
  };
  const canonical = Buffer.from(canonicalJson(payload));
  releaseEnvelope = {
    payload,
    release_hash: createHash("sha256").update(canonical).digest("hex"),
    signature: {
      algorithm: "Ed25519",
      key_id: keyId,
      value: sign(null, canonical, privateKey).toString("hex"),
    },
  };

  let browser;
  try {
    browser = await chromium.launch({
      headless: true,
      ...(process.env.MYCELIUM_CHROMIUM_PATH ? { executablePath: process.env.MYCELIUM_CHROMIUM_PATH } : {}),
      args: [
        ...(process.env.MYCELIUM_CHROMIUM_PATH ? ["--no-sandbox", "--disable-setuid-sandbox"] : []),
        "--host-resolver-rules=MAP runtime.test 127.0.0.1,MAP publisher.test 127.0.0.1,MAP api.test 127.0.0.1",
      ],
    });
    const context = await browser.newContext({ ignoreHTTPSErrors: true });
    await context.addCookies([{ name: "ambient", value: "must-not-leak", domain: "api.test", path: "/", secure: true, sameSite: "None" }]);
    const page = await context.newPage();
    const guestLogs = [];
    page.on("console", (message) => guestLogs.push(message.text()));

    // Mycelium launcher: the shortcut stores only an origin link; the app is fetched at launch.
    await page.goto(`${hostOrigin}/launcher.html`);
    await page.locator("#shortcut-name").fill("Phase 3 fixture");
    await page.locator("#shortcut-app-id").fill("studio.phase3.demo");
    await page.locator("#shortcut-origin").fill(appOrigin);
    await page.getByRole("button", { name: "Save shortcut" }).click();
    await page.getByRole("link", { name: "Open release" }).click();
    await page.locator("#key-id").fill(keyId);

    await page.locator("#launch").click();
    await page.locator("#network-consent").waitFor({ state: "visible" });
    await page.locator("#network-consent").getByRole("button", { name: "Cancel launch" }).click();
    await waitUntil(async () => (await page.locator("#status").innerText()).includes("not granted"));
    assert.match(await page.locator("#status").innerText(), /not granted/);
    assert.equal(backendRequests.length, 0, "denied capability must make no backend request");

    const transferStart = publisherRequests.length;
    const transferByteStart = publisherTransfers.length;
    await page.locator("#launch").click();
    await page.locator("#network-consent").waitFor({ state: "visible" });
    await page.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await page.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo"));
    await page.waitForFunction(() => document.querySelector("#status").textContent.includes("locally"));
    await waitUntil(() => guestLogs.some((line) => line.includes("fixture-session-token")));
    // The response is logged only from the guest's mycelium_event callback.
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(backendRequests.length, 1);
    assert.equal(backendRequests[0].method, "POST");
    assert.deepEqual(JSON.parse(backendRequests[0].body), { email: "phase3@example.test", password: "test-only-password" });
    assert.equal(backendRequests[0].headers.cookie, undefined, "ambient browser cookies must not be sent");
    assert(guestLogs.some((line) => line.includes("fixture-session-token")), "guest must receive and process the HTTPS response event");
    assert.deepEqual(publisherRequests.slice(transferStart).sort(), [
      "/apps/demo/app.wasm", "/apps/demo/publisher.public.json", "/apps/demo/release.json",
    ]);

    // Developer website/subdomain host: a separate publisher origin embeds the runtime host.
    const sitePage = await context.newPage();
    const embeddedLogs = [];
    sitePage.on("console", (message) => embeddedLogs.push(message.text()));
    await sitePage.goto(`https://publisher.test:${publisherPort}/embed`);
    const appFrame = sitePage.frameLocator("iframe");
    assert.equal(await appFrame.locator("#origin").inputValue(), appOrigin);
    assert.equal(await appFrame.locator("#app-id").inputValue(), "studio.phase3.demo");
    assert.equal(await appFrame.locator("#key-id").inputValue(), keyId);
    await appFrame.locator("#launch").click();
    await waitUntil(async () => (await appFrame.locator("#network-consent").isVisible()) ||
      !(await appFrame.locator("#status").innerText()).includes("Fetching and verifying"));
    assert(await appFrame.locator("#network-consent").isVisible(),
      `embedded host did not request consent: ${await appFrame.locator("#status").innerText()}; console=${embeddedLogs.join(" | ")}`);
    await appFrame.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await waitUntil(async () => {
      try { return (await appFrame.locator("#status").innerText()).includes("Running studio.phase3.demo"); }
      catch { return false; }
    });
    await waitUntil(() => embeddedLogs.some((line) => line.includes("fixture-session-token")));
    assert.equal(backendRequests.length, 2, "the embedded launch should make its own selected-app request");
    assert(embeddedLogs.some((line) => line.includes("fixture-session-token")), "embedded runtime should deliver the HTTPS response to the guest");

    // Cold launch has no artifact cache: the publisher is fetched again. A 503 leaves the app stopped.
    failRelease = true;
    const outagePage = await context.newPage();
    await outagePage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await outagePage.locator("#key-id").fill(keyId);
    await outagePage.locator("#launch").click();
    await outagePage.locator("#status").waitFor({ state: "visible" });
    await outagePage.waitForFunction(() => document.querySelector("#status").textContent.includes("503"));
    assert.equal(await outagePage.locator("#app").isVisible(), false);
    assert.equal(backendRequests.length, 2, "failed release retrieval must not start the guest or call its backend");

    const firstSuccessfulLaunch = publisherRequests.slice(transferStart);
    const successfulArtifactFetches = firstSuccessfulLaunch.filter((path) => path.endsWith("app.wasm")).length;
    assert.equal(successfulArtifactFetches, 2, "each launch transfers the selected artifact; the host creates no persistent cache");
    const measuredTransfers = publisherTransfers.slice(transferByteStart);
    assert.equal(measuredTransfers.length, 6, "two cold launches must each transfer descriptor, key record, and artifact");
    const transferredBytes = measuredTransfers.reduce((total, transfer) => total + transfer.size, 0);
    assert(transferredBytes > 0);
    console.log(`Phase 3 browser record: two cold launches fetched ${transferredBytes} publisher bytes; offline-like 503 failed closed; no artifact cache reused.`);
    await context.close();
  } finally {
    await browser?.close();
    await Promise.all([close(apiServer), close(publisherServer), close(hostServer)]);
    rmSync(temp, { recursive: true, force: true });
  }
});
