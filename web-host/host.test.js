import test from "node:test";
import assert from "node:assert/strict";
import {
  canonicalJson,
  rejectDuplicateJsonKeys,
  sectionHasStartSection,
  validateRelease,
  validateUi,
  verifySignedRelease,
} from "./host.js";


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
  });
  const tampered = structuredClone(signed);
  tampered.payload.app.name = "Changed after signing";
  await assert.rejects(verifySignedRelease(tampered, trustedPublisher, trustedPin), /digest does not match/);
});

test("web host rejects capabilities, unsafe paths, and unrecognized fields", () => {
  const networkRelease = structuredClone(release);
  networkRelease.payload.capabilities = [{ type: "network_egress", origins: ["https://api.example"] }];
  assert.throws(() => validateRelease(networkRelease, publisher, pin), /denies all requested capabilities/);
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

test("UI validation bounds safe structured controls and rejects duplicate IDs", () => {
  assert.equal(validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"}]}').elements.length, 1);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"button","id":"go","label":"Go"},{"type":"input","id":"go","label":"Name"}]}'), /duplicated/);
  assert.throws(() => validateUi('{"abi":"mycelium.ui.v0","title":"Hello","elements":[{"type":"text","text":"<img src=x>" ,"html":true}]}'), /unknown fields/);
});
