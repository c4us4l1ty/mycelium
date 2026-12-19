import { pathToFileURL } from "node:url";
import { resolve } from "node:path";

const FILES = [
  ["index.html", "text/html"],
  ["launcher.html", "text/html"],
  ["host.js", "javascript"],
  ["worker.js", "javascript"],
  ["launcher.js", "javascript"],
  ["host.css", "text/css"],
];

function parseCsp(value) {
  const directives = new Map();
  for (const clause of value.split(";")) {
    const [name, ...tokens] = clause.trim().split(/\s+/);
    if (!name) continue;
    const normalized = name.toLowerCase();
    if (directives.has(normalized)) throw new Error(`CSP repeats the ${normalized} directive`);
    directives.set(normalized, tokens);
  }
  return directives;
}

function hasDirective(directives, name, token) {
  return directives.get(name)?.includes(token) ?? false;
}

function exactHttpsOrigins(values, label) {
  if (!Array.isArray(values)) throw new TypeError(`${label} must be an array of HTTPS origins`);
  const origins = values.map((value) => {
    const parsed = new URL(value);
    if (parsed.protocol !== "https:" || parsed.origin !== value || parsed.username || parsed.password) {
      throw new Error(`${label} entries must be bare HTTPS origins without paths, credentials, queries, or fragments`);
    }
    return parsed.origin;
  });
  if (new Set(origins).size !== origins.length) throw new Error(`${label} contains a duplicate origin`);
  return origins;
}

export function inspectDeploymentResponse(url, response, expectedType, { connectOrigins = [], frameAncestors = [] } = {}) {
  const problems = [];
  const parsedUrl = new URL(url);
  if (parsedUrl.protocol !== "https:") problems.push("URL is not HTTPS");
  if (response.status !== 200) problems.push(`expected HTTP 200, received ${response.status}`);
  if (response.redirected || (response.url && response.url !== parsedUrl.href)) problems.push("request redirected away from the configured URL");

  const contentType = response.headers.get("Content-Type")?.split(";")[0].trim().toLowerCase();
  const contentTypeOk = expectedType === "javascript"
    ? ["text/javascript", "application/javascript"].includes(contentType)
    : contentType === expectedType;
  if (!contentTypeOk) problems.push(`unexpected Content-Type ${contentType ?? "(missing)"}`);

  const cspText = response.headers.get("Content-Security-Policy");
  if (!cspText) problems.push("Content-Security-Policy is missing");
  else {
    try {
      const csp = parseCsp(cspText);
      const allowedDirectives = new Set(["default-src", "script-src", "style-src", "worker-src", "connect-src", "img-src", "object-src", "base-uri", "frame-ancestors", "form-action"]);
      for (const directive of csp.keys()) {
        if (!allowedDirectives.has(directive)) problems.push(`CSP directive ${directive} is outside the deployment checker policy`);
      }
      const mustContain = [
        ["default-src", "'none'"],
        ["script-src", "'self'"],
        ["script-src", "'wasm-unsafe-eval'"],
        ["style-src", "'self'"],
        ["worker-src", "'self'"],
        ["connect-src", "'self'"],
        ["object-src", "'none'"],
        ["base-uri", "'none'"],
        ["form-action", "'self'"],
      ];
      for (const [directive, token] of mustContain) {
        if (!hasDirective(csp, directive, token)) problems.push(`CSP ${directive} must include ${token}`);
      }
      const expectedConnect = ["'self'", ...exactHttpsOrigins(connectOrigins, "connectOrigins")].sort();
      const actualConnect = [...(csp.get("connect-src") ?? [])].sort();
      if (actualConnect.join(" ") !== expectedConnect.join(" ")) {
        problems.push(`CSP connect-src must be exactly ${expectedConnect.join(" ")}`);
      }
      const expectedAncestors = exactHttpsOrigins(frameAncestors, "frameAncestors").sort();
      const actualAncestors = [...(csp.get("frame-ancestors") ?? [])].sort();
      if (expectedAncestors.length === 0 || actualAncestors.join(" ") !== expectedAncestors.join(" ")) {
        problems.push(`CSP frame-ancestors must exactly match the configured HTTPS site allowlist (${expectedAncestors.join(" ") || "none configured"})`);
      }
      const exactDirectives = [
        ["default-src", ["'none'"]],
        ["script-src", ["'self'", "'wasm-unsafe-eval'"]],
        ["style-src", ["'self'"]],
        ["worker-src", ["'self'"]],
        ["object-src", ["'none'"]],
        ["base-uri", ["'none'"]],
        ["form-action", ["'self'"]],
      ];
      for (const [directive, expected] of exactDirectives) {
        const actual = [...(csp.get(directive) ?? [])].sort();
        if (actual.join(" ") !== [...expected].sort().join(" ")) {
          problems.push(`CSP ${directive} must be exactly ${expected.join(" ")}`);
        }
      }
      const imageSources = [...(csp.get("img-src") ?? [])].sort();
      if (imageSources.join(" ") !== ["'self'", "data:"].sort().join(" ")) {
        problems.push("CSP img-src must be exactly 'self' data:");
      }
    } catch (error) {
      problems.push(error.message);
    }
  }

  if (response.headers.get("Origin-Agent-Cluster")?.trim() !== "?1") problems.push("Origin-Agent-Cluster: ?1 is missing");
  if (response.headers.get("X-Content-Type-Options")?.trim().toLowerCase() !== "nosniff") problems.push("X-Content-Type-Options: nosniff is missing");
  if (response.headers.get("Referrer-Policy")?.trim().toLowerCase() !== "no-referrer") problems.push("Referrer-Policy: no-referrer is missing");
  const permissionsPolicy = response.headers.get("Permissions-Policy")?.split(",").map((item) => item.trim().replace(/\s+/g, " ")).sort().join(", ");
  if (permissionsPolicy !== "camera=(), geolocation=(), microphone=(), payment=(), usb=()") {
    problems.push("Permissions-Policy must disable camera, geolocation, microphone, payment, and usb");
  }
  if (response.headers.has("X-Frame-Options")) problems.push("remove X-Frame-Options; use the exact CSP frame-ancestors allowlist");
  return problems;
}

export async function checkDeployment(baseUrl, { connectOrigins = [], frameAncestors = [] } = {}, fetchImpl = fetch) {
  let base;
  try { base = new URL(baseUrl); }
  catch { throw new Error("provide a valid HTTPS deployment directory URL"); }
  if (base.protocol !== "https:" || base.username || base.password || base.search || base.hash) {
    throw new Error("deployment URL must be HTTPS and contain no credentials, query, or fragment");
  }
  if (!base.pathname.endsWith("/")) base.pathname += "/";

  const report = [];
  for (const [file, expectedType] of FILES) {
    const url = new URL(file, base).href;
    let response;
    try { response = await fetchImpl(url, { method: "GET", redirect: "manual", cache: "no-store" }); }
    catch (error) { throw new Error(`${file}: request failed (${error.message})`); }
    const problems = inspectDeploymentResponse(url, response, expectedType, { connectOrigins, frameAncestors });
    try { await response.body?.cancel(); } catch { /* Closing the smoke-check response is best effort. */ }
    if (problems.length > 0) throw new Error(`${file}: ${problems.join("; ")}`);
    report.push({ file, status: response.status, contentType: response.headers.get("Content-Type") });
  }
  return { baseUrl: base.href, checked: report };
}

async function main() {
  const [baseUrl, ...flags] = process.argv.slice(2);
  if (!baseUrl) throw new Error("usage: node check-deployment.js https://host.example/mycelium/ --frame-ancestor https://www.example.com [--connect-origin https://publisher.example]...");
  const options = { connectOrigins: [], frameAncestors: [] };
  for (let index = 0; index < flags.length; index += 2) {
    const flag = flags[index];
    const value = flags[index + 1];
    if (!value || !["--connect-origin", "--frame-ancestor"].includes(flag)) {
      throw new Error("use repeated --connect-origin and --frame-ancestor flags, each followed by a bare HTTPS origin");
    }
    options[flag === "--connect-origin" ? "connectOrigins" : "frameAncestors"].push(value);
  }
  if (options.frameAncestors.length === 0) throw new Error("specify at least one expected --frame-ancestor HTTPS origin");
  const report = await checkDeployment(baseUrl, options);
  console.log(`Deployment header smoke check passed for ${report.baseUrl}`);
  for (const item of report.checked) console.log(`  ${item.status} ${item.file} (${item.contentType})`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
