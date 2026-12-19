import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { generateKeyPairSync, createHash, sign } from "node:crypto";
import { createServer } from "node:https";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, extname } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, firefox, webkit } from "playwright";
import { canonicalJson } from "./host.js";

const root = fileURLToPath(new URL(".", import.meta.url));
const browserEngines = { chromium, firefox, webkit };
const browserEngineName = process.env.MYCELIUM_BROWSER ?? "chromium";
const browserEngine = browserEngines[browserEngineName];
if (!browserEngine) throw new Error(`unsupported MYCELIUM_BROWSER engine: ${browserEngineName}`);
const playwrightVersion = JSON.parse(readFileSync(new URL("./node_modules/playwright/package.json", import.meta.url), "utf8")).version;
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

function networkGuest(apiOrigin, startupStatus = 0) {
  const request = JSON.stringify({
    abi: "mycelium.network-request.v0",
    type: "request",
    request_id: "login-1",
    url: `${apiOrigin}/login`,
    method: "POST",
    body: JSON.stringify({ email: "phase3@example.test", password: "test-only-password" }),
  });
  const requestBytes = [...new TextEncoder().encode(request)];
  const uiJson = JSON.stringify({
    abi: "mycelium.ui.v0",
    title: "Phase 3 test fixture",
    elements: [{ type: "text", text: "<img src=x onerror=window.myceliumXss=1>" }],
  });
  const uiBytes = [...new TextEncoder().encode(uiJson)];
  const requestPointer = 64 + uiBytes.length;
  const types = [7,
    0x60, 2, 0x7f, 0x7f, 1, 0x7f, // network_request: (ptr,len) -> i32
    0x60, 2, 0x7f, 0x7f, 0, // log: (ptr,len) -> ()
    0x60, 0, 1, 0x7f, // start: () -> i32
    0x60, 2, 0x7f, 0x7f, 0, // event: (ptr,len) -> ()
    0x60, 1, 0x7f, 1, 0x7f, // alloc: (len) -> ptr
    0x60, 2, 0x7f, 0x7f, 0, // dealloc: (ptr,len) -> ()
    0x60, 2, 0x7f, 0x7f, 0, // ui_submit: (ptr,len) -> ()
  ];
  const imports = [3,
    ...wasmName("mycelium_host_v0"), ...wasmName("network_request"), 0, 0,
    ...wasmName("mycelium_host_v0"), ...wasmName("log"), 0, 1,
    ...wasmName("mycelium_host_v0"), ...wasmName("ui_submit"), 0, 6,
  ];
  const exports = [5,
    ...wasmName("memory"), 2, 0,
    ...wasmName("mycelium_start"), 0, 3,
    ...wasmName("mycelium_event"), 0, 4,
    ...wasmName("mycelium_alloc"), 0, 5,
    ...wasmName("mycelium_dealloc"), 0, 6,
  ];
  const bodies = [
    [0, 0x41, ...s32(64), 0x41, ...s32(uiBytes.length), 0x10, 2,
      0x41, ...s32(requestPointer), 0x41, ...s32(requestBytes.length), 0x10, 0,
      0x1a, 0x41, ...s32(startupStatus), 0x0b],
    [0, 0x20, 0, 0x20, 1, 0x10, 1, 0x0b],
    [0, 0x41, ...s32(256), 0x0b],
    [0, 0x0b],
  ];
  const code = [bodies.length, ...bodies.flatMap((body) => [...u32(body.length), ...body])];
  const dataBytes = [...uiBytes, ...requestBytes];
  const data = [1, 0, 0x41, ...s32(64), 0x0b, ...u32(dataBytes.length), ...dataBytes];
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
  const myceliumCli = process.env.MYCELIUM_BIN_PATH;
  assert(myceliumCli, "CI must provide the built Mycelium CLI for the publishing conformance step");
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
  let hostCsp;
  let releaseEnvelope;
  let publisherRecord;
  let publishedDirectory;
  let artifact;
  let failRelease = false;
  let redirectEgress = false;
  let stallArtifact = false;
  let stalledArtifactCount = 0;
  let interruptedArtifactBytes = 0;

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
    send(response, 200, readFileSync(file), {
      "Content-Type": `${type}; charset=utf-8`,
      "Content-Security-Policy": hostCsp,
      "Origin-Agent-Cluster": "?1",
      "X-Content-Type-Options": "nosniff",
      "Referrer-Policy": "no-referrer",
    });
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
      const bytes = readFileSync(join(publishedDirectory, "release.json"));
      publisherTransfers.push({ path: url.pathname, size: bytes.byteLength });
      send(response, 200, bytes, { ...cors, "Content-Type": "application/json" });
    } else if (url.pathname.endsWith("/publisher.public.json")) {
      const bytes = readFileSync(join(publishedDirectory, "publisher.public.json"));
      publisherTransfers.push({ path: url.pathname, size: bytes.byteLength });
      send(response, 200, bytes, { ...cors, "Content-Type": "application/json" });
    } else if (url.pathname.endsWith("/app.wasm")) {
      if (stallArtifact) {
        stalledArtifactCount += 1;
        response.writeHead(200, { "Content-Length": artifact.byteLength, ...cors, "Content-Type": "application/wasm" });
        const partial = artifact.subarray(0, Math.max(1, Math.floor(artifact.byteLength / 3)));
        interruptedArtifactBytes = partial.byteLength;
        response.write(partial);
        return; // Keep the response open until the browser's explicit cancellation aborts it.
      }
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
    if (request.url === "/bad-embed") {
      send(response, 200, `<!doctype html><title>Untrusted parent</title><iframe src="${hostOrigin}/index.html"></iframe>`,
        { "Content-Type": "text/html; charset=utf-8" });
      return;
    }
    if (request.method === "OPTIONS") {
      send(response, 204, "", cors);
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks).toString("utf8");
    backendRequests.push({ method: request.method, url: request.url, headers: request.headers, body });
    if (redirectEgress) {
      send(response, 302, "redirect fixture", {
        ...cors,
        Location: `https://publisher.test:${publisherPort}/redirect-sink`,
      });
      return;
    }
    send(response, 200, JSON.stringify({ authenticated: true, token: "fixture-session-token" }), {
      ...cors,
      "Content-Type": "application/json",
    });
  });
  const apiPort = await listen(apiServer);
  apiOrigin = `https://api.test:${apiPort}`;
  hostCsp = [
    "default-src 'none'",
    "script-src 'self' 'wasm-unsafe-eval'",
    "style-src 'self'",
    "worker-src 'self'",
    `connect-src 'self' ${new URL(appOrigin).origin} ${apiOrigin}`,
    "img-src 'self' data:",
    "object-src 'none'",
    "base-uri 'none'",
    `frame-ancestors ${new URL(appOrigin).origin}`,
    "form-action 'self'",
  ].join("; ");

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
  const signedReleaseAt = (version) => {
    const signedPayload = structuredClone(payload);
    signedPayload.app.version = version;
    const canonical = Buffer.from(canonicalJson(signedPayload));
    return {
      payload: signedPayload,
      release_hash: createHash("sha256").update(canonical).digest("hex"),
      signature: {
        algorithm: "Ed25519",
        key_id: keyId,
        value: sign(null, canonical, privateKey).toString("hex"),
      },
    };
  };
  releaseEnvelope = signedReleaseAt("0.1.0");
  const sourceDirectory = join(temp, "release-source");
  publishedDirectory = join(temp, "publisher-webroot", "apps", "demo");
  mkdirSync(sourceDirectory, { recursive: true });
  writeFileSync(join(sourceDirectory, "release.json"), JSON.stringify(releaseEnvelope));
  writeFileSync(join(sourceDirectory, "publisher.public.json"), JSON.stringify(publisherRecord));
  writeFileSync(join(sourceDirectory, "app.wasm"), artifact);
  const publishOutput = execFileSync(myceliumCli, [
    "publish", "--release-dir", sourceDirectory, "--destination", publishedDirectory, "--origin", appOrigin,
  ], { encoding: "utf8" });
  assert(publishOutput.includes("Published studio.phase3.demo@0.1.0"), "CLI must report the published app version");
  artifact = readFileSync(join(publishedDirectory, "app.wasm"));
  publisherRecord = JSON.parse(readFileSync(join(publishedDirectory, "publisher.public.json"), "utf8"));
  assert(artifact.equals(Buffer.from(networkGuest(apiOrigin))),
    "the web publisher must serve the bytes staged by the Mycelium publishing command");
  const publishNextRelease = (version) => {
    releaseEnvelope = signedReleaseAt(version);
    writeFileSync(join(publishedDirectory, "release.json"), JSON.stringify(releaseEnvelope));
  };
  const publishNextArtifact = (nextArtifact) => {
    artifact = Buffer.from(nextArtifact);
    payload.artifact.size = artifact.byteLength;
    payload.artifact.sha256 = createHash("sha256").update(artifact).digest("hex");
    writeFileSync(join(publishedDirectory, "app.wasm"), artifact);
  };

  let browser;
  try {
    browser = await browserEngine.launch({
      headless: true,
      ...(browserEngineName === "chromium" && process.env.MYCELIUM_CHROMIUM_PATH
        ? { executablePath: process.env.MYCELIUM_CHROMIUM_PATH }
        : {}),
      ...(browserEngineName === "chromium" ? {
        args: [
          ...(process.env.MYCELIUM_CHROMIUM_PATH ? ["--no-sandbox", "--disable-setuid-sandbox"] : []),
          "--host-resolver-rules=MAP runtime.test 127.0.0.1,MAP publisher.test 127.0.0.1,MAP api.test 127.0.0.1",
        ],
      } : {}),
    });
    console.log(`Browser matrix record: engine=${browserEngineName} version=${browser.version()} playwright=${playwrightVersion} node=${process.version}`);
    const context = await browser.newContext({ ignoreHTTPSErrors: true });
    await context.addCookies([{ name: "ambient", value: "must-not-leak", domain: "api.test", path: "/", secure: true, sameSite: "None" }]);
    const page = await context.newPage();
    const guestLogs = [];
    page.on("console", (message) => guestLogs.push(message.text()));

    // Mycelium launcher: the shortcut stores only an origin link; the app is fetched at launch.
    await page.goto(`${hostOrigin}/launcher.html`);
    assert.equal(await page.evaluate(() => self.originAgentCluster), true,
      `${browserEngineName} runtime host must apply the origin-keyed agent cluster response header`);
    await page.locator("#shortcut-name").fill("Phase 3 fixture");
    await page.locator("#shortcut-app-id").fill("studio.phase3.demo");
    await page.locator("#shortcut-origin").fill(appOrigin);
    await page.getByRole("button", { name: "Save shortcut" }).click();
    await page.getByRole("link", { name: "Open release" }).click();
    await page.locator("#key-id").fill(keyId);
    assert.equal(publisherRequests.length, 0, "saving/searching shortcuts must not fetch or cache unchosen apps");

    const denialTransferStart = publisherTransfers.length;
    await page.locator("#launch").click();
    await page.locator("#network-consent").waitFor({ state: "visible" });
    const consentDialog = page.getByRole("dialog", { name: "Network access request" });
    assert.equal(await consentDialog.count(), 1, "network consent must have an accessible dialog name");
    assert.match(await page.locator("#network-consent-description").innerText(), /Phase 3 Test Fixture.*requests HTTPS access/);
    assert.deepEqual(await page.locator("#network-consent-origins li").allInnerTexts(), [apiOrigin],
      "consent must expose the exact signed origin in text");
    await page.keyboard.press("Escape");
    await waitUntil(async () => (await page.locator("#status").innerText()).includes("not granted"));
    assert.equal(await page.locator("#network-consent").evaluate((dialog) => dialog.open), false,
      "Escape must dismiss the modal capability prompt");
    assert.equal(await page.evaluate(() => document.activeElement?.id), "launch",
      "keyboard dismissal should restore focus to the launch control");
    assert.match(await page.locator("#status").innerText(), /not granted/);
    assert.equal(backendRequests.length, 0, "denied capability must make no backend request");
    assert.deepEqual(publisherTransfers.slice(denialTransferStart).map((transfer) => transfer.path).sort(),
      ["/apps/demo/publisher.public.json", "/apps/demo/release.json"],
      "network denial must happen before transferring the Wasm artifact");

    const transferStart = publisherRequests.length;
    const transferByteStart = publisherTransfers.length;
    const firstLaunchStart = Date.now();
    await page.locator("#launch").click();
    await page.locator("#network-consent").waitFor({ state: "visible" });
    await page.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await page.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo"));
    await page.waitForFunction(() => document.querySelector("#status").textContent.includes("locally"));
    const firstColdStartMs = Date.now() - firstLaunchStart;
    assert.equal(await page.evaluate(() => localStorage.getItem("mycelium.version-floor.v0:studio.phase3.demo")), "0.1.0",
      "a verified launch should persist the browser's best-effort version floor");
    await waitUntil(() => guestLogs.some((line) => line.includes("fixture-session-token")));
    const injectionText = "<img src=x onerror=window.myceliumXss=1>";
    await page.locator("#app-ui").getByText(injectionText, { exact: true }).waitFor();
    assert.equal(await page.locator("#app-ui img").count(), 0, "guest markup must be rendered as text, never trusted HTML");
    assert.equal(await page.evaluate(() => window.myceliumXss), undefined, "guest UI text must not execute script");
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

    // Accept a signed update, then prove a later-served older release is rejected by the local high-water mark.
    publishNextRelease("0.2.0");
    await page.locator("#launch").click();
    await page.locator("#network-consent").waitFor({ state: "visible" });
    await page.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await page.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo@0.2.0"));
    await waitUntil(() => backendRequests.length === 2);
    assert.equal(await page.evaluate(() => localStorage.getItem("mycelium.version-floor.v0:studio.phase3.demo")), "0.2.0");

    // A correctly signed newer release whose guest startup fails must not advance rollback state or perform queued egress.
    const stableArtifact = artifact;
    const stableVersion = "0.2.0";
    publishNextArtifact(networkGuest(apiOrigin, 1));
    publishNextRelease("0.3.0");
    const failedStartPage = await context.newPage();
    await failedStartPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await failedStartPage.locator("#key-id").fill(keyId);
    await failedStartPage.locator("#launch").click();
    await failedStartPage.locator("#network-consent").waitFor({ state: "visible" });
    await failedStartPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await failedStartPage.waitForFunction(() => document.querySelector("#status").textContent.includes("Guest startup failed with status 1"));
    assert.equal(await failedStartPage.locator("#app").isVisible(), false,
      "guest UI from a failed startup must remain buffered and undisplayed");
    assert.equal(await failedStartPage.evaluate(() => localStorage.getItem("mycelium.version-floor.v0:studio.phase3.demo")), stableVersion,
      "a failed startup must not advance the browser rollback floor");
    assert.equal(backendRequests.length, 2, "network requests queued during failed startup must never leave the worker");
    publishNextArtifact(stableArtifact);
    publishNextRelease(stableVersion);

    publishNextRelease("0.1.0");
    const staleTransferStart = publisherTransfers.length;
    const stalePage = await context.newPage();
    await stalePage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await stalePage.locator("#key-id").fill(keyId);
    await stalePage.locator("#launch").click();
    await stalePage.waitForFunction(() => document.querySelector("#status").textContent.includes("stale release rejected"));
    assert.equal(await stalePage.locator("#app").isVisible(), false);
    assert.deepEqual(publisherTransfers.slice(staleTransferStart).map((transfer) => transfer.path).sort(),
      ["/apps/demo/publisher.public.json", "/apps/demo/release.json"],
      "a stale signed descriptor must be rejected before transferring its app artifact");
    assert.equal(backendRequests.length, 2, "a rolled-back signed version must not execute or call the backend");
    publishNextRelease("0.2.0");

    // An in-progress artifact transfer can be canceled; the partial bytes never reach a guest worker.
    const interruptedPage = await context.newPage();
    await interruptedPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await interruptedPage.locator("#key-id").fill(keyId);
    stallArtifact = true;
    const previousStalls = stalledArtifactCount;
    await interruptedPage.locator("#launch").click();
    await interruptedPage.locator("#network-consent").waitFor({ state: "visible" });
    await interruptedPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await waitUntil(() => stalledArtifactCount > previousStalls);
    await interruptedPage.locator("#cancel-launch").click();
    await interruptedPage.waitForFunction(() => document.querySelector("#status").textContent.includes("interrupted"));
    assert.equal(await interruptedPage.locator("#app").isVisible(), false);
    assert(interruptedArtifactBytes > 0 && interruptedArtifactBytes < artifact.byteLength,
      "the test must abort after receiving only a partial artifact");
    assert.equal(backendRequests.length, 2, "an interrupted transfer cannot start app code");
    stallArtifact = false;

    // Canceling the consent prompt aborts the launch request, not only its visual dialog.
    const canceledConsentPage = await context.newPage();
    await canceledConsentPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await canceledConsentPage.locator("#key-id").fill(keyId);
    const canceledConsentTransferStart = publisherTransfers.length;
    await canceledConsentPage.locator("#launch").click();
    await canceledConsentPage.locator("#network-consent").waitFor({ state: "visible" });
    await canceledConsentPage.locator("#network-consent").getByRole("button", { name: "Cancel launch" }).click();
    await canceledConsentPage.waitForFunction(() => document.querySelector("#status").textContent.includes("not granted"));
    assert.equal(await canceledConsentPage.locator("#network-consent").evaluate((dialog) => dialog.open), false,
      "canceling consent must close the modal promptly");
    assert.deepEqual(publisherTransfers.slice(canceledConsentTransferStart).map((transfer) => transfer.path).sort(),
      ["/apps/demo/publisher.public.json", "/apps/demo/release.json"],
      "canceling consent must not transfer the Wasm artifact");
    assert.equal(backendRequests.length, 2);

    // Offline at launch fails before execution; no cached artifact is silently used.
    const offlinePage = await context.newPage();
    await offlinePage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await offlinePage.locator("#key-id").fill(keyId);
    await context.setOffline(true);
    await offlinePage.locator("#launch").click();
    await waitUntil(async () => !(await offlinePage.locator("#status").innerText()).includes("Fetching and verifying"));
    assert.equal(await offlinePage.locator("#app").isVisible(), false);
    assert.equal(backendRequests.length, 2, "offline launch cannot use an unrequested or cached app artifact");
    await context.setOffline(false);

    // A modified artifact with a still-valid signed descriptor must fail the digest check before worker startup.
    const trustedArtifact = artifact;
    artifact = Buffer.from(artifact);
    artifact[artifact.length - 1] ^= 0x01;
    const tamperedPage = await context.newPage();
    await tamperedPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await tamperedPage.locator("#key-id").fill(keyId);
    await tamperedPage.locator("#launch").click();
    await tamperedPage.locator("#network-consent").waitFor({ state: "visible" });
    await tamperedPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await tamperedPage.waitForFunction(() => document.querySelector("#status").textContent.includes("artifact digest does not match"));
    assert.equal(await tamperedPage.locator("#app").isVisible(), false);
    assert.equal(backendRequests.length, 2, "artifact tampering must be detected before guest code and backend requests");
    artifact = trustedArtifact;

    // Developer website/subdomain host: a separate publisher origin embeds the runtime host.
    const sitePage = await context.newPage();
    const embeddedLogs = [];
    sitePage.on("console", (message) => embeddedLogs.push(message.text()));
    await sitePage.goto(`https://publisher.test:${publisherPort}/embed`);
    const appFrame = sitePage.frameLocator("iframe");
    assert.equal(await appFrame.locator("#launch").isVisible(), true);
    assert.equal(await appFrame.locator("#launch").evaluate(() => isSecureContext), true,
      "embedded host must run in a secure HTTPS context with the tested CSP response policy");
    assert.equal(await appFrame.locator("#launch").evaluate(() => self.originAgentCluster), true,
      `${browserEngineName} embedded runtime must retain its origin-keyed agent cluster`);
    assert.equal(await appFrame.locator("#launch").evaluate(() => {
      try { void parent.document; return false; } catch (error) { return error.name === "SecurityError"; }
    }), true, "cross-origin publisher page must not read the runtime document");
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
    assert.equal(backendRequests.length, 3, "the embedded launch should make its own selected-app request");
    assert(embeddedLogs.some((line) => line.includes("fixture-session-token")), "embedded runtime should deliver the HTTPS response to the guest");

    // The host's exact frame-ancestors policy rejects an unrelated HTTPS parent origin.
    const hostileParent = await context.newPage();
    const hostileMessages = [];
    hostileParent.on("console", (message) => hostileMessages.push(message.text()));
    await hostileParent.goto(`${apiOrigin}/bad-embed`);
    await waitUntil(() => hostileMessages.some((message) => message.includes("frame-ancestors")));
    assert(hostileMessages.some((message) => message.includes("frame-ancestors")), "unlisted embedding origins must be blocked by CSP");

    // A real HTTPS 302 toward a different origin must fail at Fetch redirect:error, without reaching the target.
    redirectEgress = true;
    const redirectRequestStart = backendRequests.length;
    const redirectPage = await context.newPage();
    await redirectPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await redirectPage.locator("#key-id").fill(keyId);
    await redirectPage.locator("#launch").click();
    await redirectPage.locator("#network-consent").waitFor({ state: "visible" });
    await redirectPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
    await redirectPage.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo"));
    await waitUntil(() => backendRequests.length > redirectRequestStart);
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert(backendRequests.slice(redirectRequestStart).some((request) => request.url === "/login"),
      "the browser must attempt the signed API origin before its redirect is rejected");
    assert.equal(publisherRequests.includes("/redirect-sink"), false,
      "redirect target must not receive a follow-up request from the guest network capability");
    redirectEgress = false;

    // Cold launch has no artifact cache: the publisher is fetched again. A 503 leaves the app stopped.
    const backendRequestsBeforeOutage = backendRequests.length;
    failRelease = true;
    const outagePage = await context.newPage();
    await outagePage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
    await outagePage.locator("#key-id").fill(keyId);
    await outagePage.locator("#launch").click();
    await outagePage.locator("#status").waitFor({ state: "visible" });
    await outagePage.waitForFunction(() => document.querySelector("#status").textContent.includes("503"));
    assert.equal(await outagePage.locator("#app").isVisible(), false);
    assert.equal(backendRequests.length, backendRequestsBeforeOutage,
      "failed release retrieval must not start the guest or call its backend");

    const measuredTransfers = publisherTransfers.slice(transferByteStart);
    const artifactTransfers = measuredTransfers.filter((transfer) => transfer.path.endsWith("app.wasm")).length;
    assert.equal(artifactTransfers, 6,
      "four successful worker starts plus failed-startup and tampered fixtures transfer artifacts; only four workers start");
    assert.equal(measuredTransfers.length, 24,
      "four successful launches, failed-startup and tampered attempts transfer artifacts; canceled-consent, stale, and interrupted attempts stop after metadata");
    const completedResponseBytes = measuredTransfers.reduce((total, transfer) => total + transfer.size, 0);
    assert(completedResponseBytes > 0);
    console.log(`Phase 3 browser record: initial cold start ${firstColdStartMs} ms; 4 guests started (3 backend responses succeeded, redirect blocked), failed-startup egress/UI suppressed, tampered artifact rejected; ${completedResponseBytes} complete publisher-response bytes counted (stale/interrupted metadata included, partial bytes excluded); canceled after ${interruptedArtifactBytes}/${artifact.byteLength} artifact bytes; rollback, offline, and 503 failed closed; no artifact cache reused.`);

    if (process.env.MYCELIUM_CPP_FIXTURE_WASM) {
      const backendRequestsBeforeCppFixture = backendRequests.length;
      failRelease = false;
      const cppArtifact = readFileSync(process.env.MYCELIUM_CPP_FIXTURE_WASM);
      publishNextArtifact(cppArtifact);
      publishNextRelease("0.3.0");
      const cppPage = await context.newPage();
      await cppPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
      await cppPage.locator("#key-id").fill(keyId);
      await cppPage.locator("#launch").click();
      await cppPage.locator("#network-consent").waitFor({ state: "visible" });
      await cppPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
      await cppPage.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo@0.3.0"));
      await cppPage.locator("#app-frame").waitFor({ state: "visible" });
      const canvasPixel = (x, y) => cppPage.locator("#app-frame").evaluate((canvas, point) =>
        Array.from(canvas.getContext("2d").getImageData(point.x, point.y, 1, 1).data), { x, y });
      assert.deepEqual(await canvasPixel(3, 4), [24, 128, 220, 255], "C++ game must render its initial player position in the selected browser engine");
      await cppPage.locator("#app-ui").getByRole("button", { name: "Move right" }).click();
      await cppPage.waitForFunction(() => {
        const canvas = document.querySelector("#app-frame");
        return canvas && !canvas.hidden &&
          Array.from(canvas.getContext("2d").getImageData(4, 4, 1, 1).data).join(",") === "24,128,220,255";
      });
      assert.deepEqual(await canvasPixel(3, 4), [0, 0, 0, 255], "C++ game event must clear the previous player position");
      assert.equal(backendRequests.length, backendRequestsBeforeCppFixture,
        "the framebuffer fixture has no network import or backend traffic");
      console.log("Phase 2 C++ browser record: signed C++ framebuffer guest started in the selected browser engine and moved its pixel through a host button event.");
    }

    if (process.env.MYCELIUM_C_FIXTURE_WASM) {
      const backendRequestsBeforeCFixture = backendRequests.length;
      const cArtifact = readFileSync(process.env.MYCELIUM_C_FIXTURE_WASM);
      publishNextArtifact(cArtifact);
      publishNextRelease("0.4.0");
      const cPage = await context.newPage();
      await cPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
      await cPage.locator("#key-id").fill(keyId);
      await cPage.locator("#launch").click();
      await cPage.locator("#network-consent").waitFor({ state: "visible" });
      await cPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
      await cPage.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo@0.4.0"));
      await cPage.locator("#app-frame").waitFor({ state: "visible" });
      const canvasPixel = (x, y) => cPage.locator("#app-frame").evaluate((canvas, point) =>
        Array.from(canvas.getContext("2d").getImageData(point.x, point.y, 1, 1).data), { x, y });
      assert.deepEqual(await canvasPixel(3, 4), [24, 128, 220, 255], "C game must render its initial pixel in the selected browser engine");
      await cPage.locator("#app-ui").getByRole("button", { name: "Move right" }).click();
      await cPage.waitForFunction(() => {
        const canvas = document.querySelector("#app-frame");
        return canvas && !canvas.hidden &&
          Array.from(canvas.getContext("2d").getImageData(4, 4, 1, 1).data).join(",") === "24,128,220,255";
      });
      assert.deepEqual(await canvasPixel(3, 4), [0, 0, 0, 255], "C event must clear the previous pixel");
      assert.equal(backendRequests.length, backendRequestsBeforeCFixture,
        "the C framebuffer fixture has no network import or backend traffic");
      console.log("Phase 2 C browser record: signed C framebuffer guest started in the selected browser engine and moved its pixel through a host button event.");
    }

    if (process.env.MYCELIUM_RUST_FIXTURE_WASM) {
      const backendRequestsBeforeRustFixture = backendRequests.length;
      const rustArtifact = readFileSync(process.env.MYCELIUM_RUST_FIXTURE_WASM);
      publishNextArtifact(rustArtifact);
      publishNextRelease("0.5.0");
      const rustPage = await context.newPage();
      const rustLogs = [];
      rustPage.on("console", (message) => rustLogs.push(message.text()));
      await rustPage.goto(`${hostOrigin}/index.html?origin=${encodeURIComponent(appOrigin)}&appId=studio.phase3.demo`);
      await rustPage.locator("#key-id").fill(keyId);
      await rustPage.locator("#launch").click();
      await rustPage.locator("#network-consent").waitFor({ state: "visible" });
      await rustPage.locator("#network-consent").getByRole("button", { name: "Allow for this launch" }).click();
      await rustPage.waitForFunction(() => document.querySelector("#status").textContent.includes("Running studio.phase3.demo@0.5.0"));
      await rustPage.waitForFunction(() => document.querySelector("#app-title").textContent === "Rust SDK framebuffer fixture");
      await rustPage.locator("#app-frame").waitFor({ state: "visible" });
      const canvasPixel = (x, y) => rustPage.locator("#app-frame").evaluate((canvas, point) =>
        Array.from(canvas.getContext("2d").getImageData(point.x, point.y, 1, 1).data), { x, y });
      assert.deepEqual(await canvasPixel(3, 4), [24, 128, 220, 255], "Rust game must render its initial pixel in the selected browser engine");
      await rustPage.locator("#app-ui").getByRole("button", { name: "Move right" }).click();
      await rustPage.waitForFunction(() => {
        const canvas = document.querySelector("#app-frame");
        return canvas && !canvas.hidden &&
          Array.from(canvas.getContext("2d").getImageData(4, 4, 1, 1).data).join(",") === "24,128,220,255";
      });
      assert.deepEqual(await canvasPixel(3, 4), [0, 0, 0, 255], "Rust event must clear the previous pixel");
      assert(rustLogs.some((line) => line.includes("Rust guest fixture started")), "Rust SDK fixture must run in the selected browser engine Wasm runtime");
      assert.equal(backendRequests.length, backendRequestsBeforeRustFixture,
        "the Rust ABI fixture has no network import or backend traffic");
      console.log("Phase 2 Rust browser record: signed Rust framebuffer guest started in the selected browser engine and moved its pixel through a host button event.");
    }
    await context.close();
  } finally {
    await browser?.close();
    await Promise.all([close(apiServer), close(publisherServer), close(hostServer)]);
    rmSync(temp, { recursive: true, force: true });
  }
});
