const STORAGE_KEY = "mycelium.launcher.shortcuts.v0";
const MAX_SHORTCUTS = 100;

export function validateAppId(value) {
  return typeof value === "string" && value.length >= 3 && value.length <= 128 &&
    /^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(value);
}

export function normalizeReleaseOrigin(value) {
  const origin = new URL(value);
  if (origin.protocol !== "https:" || origin.username || origin.password || origin.search || origin.hash) {
    throw new Error("release origin must be an HTTPS directory URL without credentials, query, or fragment");
  }
  if (!origin.pathname.endsWith("/")) origin.pathname += "/";
  return origin.href;
}

export function validateShortcut(value) {
  if (!value || typeof value !== "object" || Array.isArray(value) ||
      Object.keys(value).sort().join(",") !== "appId,name,origin") {
    throw new Error("shortcut fields are invalid");
  }
  if (!validateAppId(value.appId)) throw new Error("shortcut app ID is invalid");
  if (typeof value.name !== "string" || !value.name.trim() || new TextEncoder().encode(value.name).length > 120) {
    throw new Error("shortcut name must be 1–120 UTF-8 bytes");
  }
  return { appId: value.appId, name: value.name.trim(), origin: normalizeReleaseOrigin(value.origin) };
}

function loadShortcuts() {
  try {
    const value = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]");
    if (!Array.isArray(value) || value.length > MAX_SHORTCUTS) return [];
    return value.map(validateShortcut);
  } catch { return []; }
}

function saveShortcuts(shortcuts) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(shortcuts));
}

function renderShortcuts(shortcuts) {
  const root = document.querySelector("#shortcuts");
  const search = document.querySelector("#search").value.trim().toLowerCase();
  root.replaceChildren();
  const visible = shortcuts.filter((item) => `${item.name} ${item.appId} ${item.origin}`.toLowerCase().includes(search));
  const empty = document.querySelector("#empty");
  empty.hidden = visible.length !== 0;
  empty.textContent = shortcuts.length === 0 ? "No shortcuts saved yet." : "No shortcuts match this search.";
  for (const item of visible) {
    const card = document.createElement("article");
    const heading = document.createElement("h2");
    heading.textContent = item.name;
    const id = document.createElement("p");
    id.textContent = item.appId;
    const location = document.createElement("p");
    location.textContent = item.origin;
    const actions = document.createElement("div");
    actions.className = "row";
    const open = document.createElement("a");
    const query = new URLSearchParams({ origin: item.origin, appId: item.appId });
    open.href = `index.html?${query.toString()}`;
    open.textContent = "Open release";
    open.className = "launcher-open";
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "Remove shortcut";
    remove.addEventListener("click", () => {
      const next = shortcuts.filter((saved) => saved.appId !== item.appId || saved.origin !== item.origin);
      saveShortcuts(next);
      renderShortcuts(next);
      setStatus("Shortcut removed. No app artifact was cached.");
    });
    actions.append(open, remove);
    card.append(heading, id, location, actions);
    root.append(card);
  }
}

function setStatus(message, isError = false) {
  const status = document.querySelector("#launcher-status");
  status.textContent = message;
  status.dataset.kind = isError ? "error" : "success";
}

function initLauncher() {
  let shortcuts = loadShortcuts();
  renderShortcuts(shortcuts);
  document.querySelector("#search").addEventListener("input", () => renderShortcuts(shortcuts));
  document.querySelector("#add-form").addEventListener("submit", (event) => {
    event.preventDefault();
    try {
      const shortcut = validateShortcut({
        name: document.querySelector("#shortcut-name").value,
        appId: document.querySelector("#shortcut-app-id").value.trim(),
        origin: document.querySelector("#shortcut-origin").value.trim(),
      });
      if (shortcuts.some((saved) => saved.appId === shortcut.appId && saved.origin === shortcut.origin)) {
        throw new Error("this shortcut already exists");
      }
      if (shortcuts.length >= MAX_SHORTCUTS) throw new Error("shortcut list reached its local limit");
      shortcuts = [...shortcuts, shortcut];
      saveShortcuts(shortcuts);
      renderShortcuts(shortcuts);
      event.currentTarget.reset();
      setStatus("Shortcut saved locally. Publisher trust is not stored; provide an independently trusted key fingerprint on launch.");
    } catch (error) { setStatus(error.message || "Shortcut could not be saved.", true); }
  });
}

if (typeof document !== "undefined") initLauncher();
