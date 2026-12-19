// Deterministically regenerate the cross-language release verification fixture.
// The hard-coded Ed25519 seed is TEST ONLY and MUST NOT be used for a real app.
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { canonicalJson } from "../web-host/host.js";

const output = new URL("../tests/vectors/release-v0/", import.meta.url);
mkdirSync(output, { recursive: true });
const seed = Buffer.alloc(32, 0x42);
const privateKey = createPrivateKey({
  key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
  format: "der",
  type: "pkcs8",
});
const publicDer = createPublicKey(privateKey).export({ format: "der", type: "spki" });
const publicKey = publicDer.subarray(-32);
const keyId = createHash("sha256").update(publicKey).digest("hex");
const artifact = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
const payload = {
  format: "mycelium.release.v0",
  app: { id: "test.shared-vector", name: "Cross-language Vector", version: "1.2.3" },
  abi: "mycelium.host.v0",
  target: "wasm32-unknown-unknown",
  artifact: {
    path: "app.wasm",
    media_type: "application/wasm",
    size: artifact.byteLength,
    sha256: createHash("sha256").update(artifact).digest("hex"),
  },
  capabilities: [],
  origins: ["https://publisher.example/apps/shared-vector/"],
};
const canonical = Buffer.from(canonicalJson(payload), "utf8");
const release = {
  payload,
  release_hash: createHash("sha256").update(canonical).digest("hex"),
  signature: {
    algorithm: "Ed25519",
    key_id: keyId,
    value: sign(null, canonical, privateKey).toString("hex"),
  },
};
const publisher = {
  format: "mycelium.publisher-key.v0",
  key_id: keyId,
  algorithm: "Ed25519",
  public_key: publicKey.toString("hex"),
};
const pin = {
  format: "mycelium.trust-pin.v0",
  app_id: payload.app.id,
  key_id: keyId,
};
writeFileSync(new URL("release.json", output), `${JSON.stringify(release, null, 2)}\n`);
writeFileSync(new URL("publisher.public.json", output), `${JSON.stringify(publisher, null, 2)}\n`);
writeFileSync(new URL("trust-pin.json", output), `${JSON.stringify(pin, null, 2)}\n`);
writeFileSync(new URL("app.wasm", output), artifact);
