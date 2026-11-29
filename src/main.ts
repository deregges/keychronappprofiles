import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { enable, disable, isEnabled } from "@tauri-apps/plugin-autostart";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { open } from "@tauri-apps/plugin-dialog";

type Rule = { exe: string; slot: number; path?: string | null };
type DeviceConfig = { default_slot: number | null; rules: Rule[] };
type Config = { enabled: boolean; auto_update: boolean; devices: Record<string, DeviceConfig>; browser_dirs: string[] };
type Status = { foreground: string | null; applied: Record<string, number>; error: string | null };
type Profile = { name: string; index: number; color: string; icon: string; hidden: boolean };
type SourceInfo = { label: string; path: string; devices: string[] };
type Sources = { sources: SourceInfo[]; searched: number };
type Device = {
  key: string; name: string; connected: boolean; wired: boolean;
  active_slot: number | null; dpi: number | null; polling: string | null; battery: number | null; profiles: Profile[];
  /** False when the Launcher's names weren't found and slots show as "Slot N". */
  named: boolean;
};
type AppInfo = { exe: string; path: string; title: string };

/** Cards with more apps than this show the first (MAX_CHIPS - 1) and a "+N more" chip. */
const MAX_CHIPS = 4;
const DEVICE_KEY = "selected-device";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

let config: Config;
let status: Status = { foreground: null, applied: {}, error: null };
let devices: Device[] = [];
let selected: string | null = (() => { try { return localStorage.getItem(DEVICE_KEY); } catch { return null; } })();
let devicesLoaded = false;
let sources: Sources = { sources: [], searched: 0 };
let pendingUpdate: Update | null = null;
let pickerSlot = 0;
/** "device/slot" of cards whose "+N more" chip was expanded. */
const expanded = new Set<string>();

const device = () => devices.find((d) => d.key === selected);
const profiles = () => device()?.profiles ?? [];
const deviceConfig = (): DeviceConfig | undefined => (selected ? config.devices[selected] : undefined);
/** Config for the selected device, created on first change. New devices leave other apps unchanged. */
const editDeviceConfig = (): DeviceConfig => (config.devices[selected!] ??= { default_slot: null, rules: [] });

const profileName = (slot: number | null | undefined) =>
  slot == null ? "–" : profiles().find((p) => p.index === slot)?.name ?? `Slot ${slot + 1}`;

async function save() {
  await invoke("save_config", { config });
  render();
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]) {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

function selectDevice(key: string) {
  selected = key;
  try { localStorage.setItem(DEVICE_KEY, key); } catch { /* per-viewer convenience only */ }
  $<HTMLInputElement>("profile-filter").value = "";
  render();
}

function render() {
  $<HTMLInputElement>("enabled").checked = config.enabled;
  $<HTMLInputElement>("auto-update").checked = config.auto_update;
  renderDevices();
  renderPill();
  renderStatus();
  $("names-note").hidden = !device() || device()!.named;
  renderCards();
  renderDefault();
  renderSources();
}

function renderSources() {
  const btn = $("sources-btn");
  const list = sources.sources;
  btn.textContent = !list.length ? "not found" : list.length === 1 ? list[0].label : `${list[0].label} +${list.length - 1}`;
  if ($<HTMLDialogElement>("browsers").open) renderBrowsersDialog();
}

function renderBrowsersDialog() {
  const row = (main: string, sub: string, extra?: Node) =>
    el("li", {}, el("div", { className: "grow" }, el("strong", {}, main), el("span", { className: "path muted small", title: sub }, sub)), extra ?? "");
  const names = (keys: string[]) => keys.map((k) => devices.find((d) => d.key === k)?.name ?? `Mouse ${(Number(k) & 0xffff).toString(16).toUpperCase().padStart(4, "0")}`).join(", ");

  $("sources-list").replaceChildren(
    ...(sources.sources.length
      ? sources.sources.map((s) => row(s.label, s.path, el("span", { className: "muted small" }, s.devices.length ? names(s.devices) : "older copy")))
      : [el("li", { className: "empty-row" }, "No Keychron Launcher data found yet.")]),
  );
  $("searched").textContent = sources.searched ? `Looked at ${sources.searched} browser profiles.` : "";
  $("folders-list").replaceChildren(
    ...(config.browser_dirs.length
      ? config.browser_dirs.map((f) => row(f.split(/[\\/]/).filter(Boolean).slice(-2).join("\\") || f, f,
          el("button", { type: "button", className: "ghost small", onclick: () => removeFolder(f) }, "Remove")))
      : [el("li", { className: "empty-row" }, "None. Add one if your browser keeps its data somewhere unusual.")]),
  );
}

function openBrowsersDialog() {
  $("folder-error").hidden = true;
  renderBrowsersDialog();
  $<HTMLDialogElement>("browsers").showModal();
}

async function addFolder() {
  const picked = await open({ directory: true, multiple: false, title: "Choose the browser's user data or profile folder" });
  if (typeof picked !== "string") return;
  const errBox = $("folder-error");
  errBox.hidden = true;
  try {
    config = await invoke<Config>("add_browser_dir", { path: picked });
    config.devices ??= {};
    await reload();
  } catch (e) {
    errBox.textContent = String(e);
    errBox.hidden = false;
  }
}

async function removeFolder(path: string) {
  config = await invoke<Config>("remove_browser_dir", { path });
  config.devices ??= {};
  await reload();
}

/** Device switcher, only when the Launcher knows (or we see) more than one mouse. */
function renderDevices() {
  const box = $("devices");
  box.hidden = devices.length < 2;
  box.replaceChildren(
    ...devices.map((d) =>
      el("button", {
        className: "device" + (d.key === selected ? " on" : ""),
        title: d.connected ? d.name : `${d.name} (not connected)`,
        onclick: () => selectDevice(d.key),
      },
        el("span", { className: "conn" + (d.connected ? " up" : "") }),
        d.name,
      ),
    ),
  );
}

function renderPill() {
  const pill = $("mouse");
  const d = device();
  let text: string, ok = false;
  if (!devicesLoaded) text = "Looking for mouse…";
  else if (!d) text = "No Keychron mouse found";
  else if (!d.connected) text = "Not connected";
  else {
    ok = true;
    const parts = ["Connected" + (d.wired ? " by cable" : "")];
    if (d.active_slot != null) parts.push(profileName(d.active_slot));
    if (d.dpi != null) parts.push(`${d.dpi} DPI`);
    if (d.polling) parts.push(d.polling);
    if (d.battery != null) parts.push(`${d.battery}% battery`);
    text = parts.join(" · ");
  }
  pill.textContent = text;
  pill.className = "pill " + (ok ? "ok" : "warn");
}

function renderStatus() {
  $("fg").textContent = status.foreground ?? "–";
  $("applied").textContent = selected ? profileName(status.applied[selected]) : "–";
  const e = $("err");
  e.hidden = !status.error;
  e.textContent = status.error ?? "";
}

function renderCards() {
  const visible = profiles().filter((p) => !p.hidden);
  const rulesAll = deviceConfig()?.rules ?? [];
  const filterBox = $<HTMLInputElement>("profile-filter");
  const q = filterBox.value.trim().toLowerCase();
  const has = (s: string) => q !== "" && s.toLowerCase().includes(q);
  const d = device();

  const box = $("profiles");
  box.replaceChildren();
  let shown = 0;
  for (const p of visible) {
    const rules = rulesAll.filter((r) => r.slot === p.index);
    const nameHit = has(p.name);
    const appHit = rules.some((r) => has(r.exe));
    if (q && !nameHit && !appHit) continue;
    shown++;
    const active = d?.active_slot === p.index;
    const isDefault = deviceConfig()?.default_slot === p.index;
    const id = `${selected}/${p.index}`;

    // Long lists collapse behind "+N more" unless expanded or the filter matched an app.
    const all = expanded.has(id) || appHit || rules.length <= MAX_CHIPS;
    const visibleRules = all ? rules : rules.slice(0, MAX_CHIPS - 1);
    const more = rules.length - visibleRules.length;
    const chips = visibleRules.map((r) =>
      el("li", { className: "chip" + (has(r.exe) ? " hit" : ""), title: r.path ?? r.exe },
        el("span", { className: "name" }, r.exe),
        el("button", {
          className: "x", title: "Detach",
          onclick: () => { const c = editDeviceConfig(); c.rules = c.rules.filter((x) => x !== r); save(); },
        }, "×"),
      ),
    );
    const card = el("article", { className: "card profile" + (active ? " active" : "") },
      el("div", { className: "head" },
        el("span", { className: "dot" }),
        el("span", { className: "title" + (nameHit ? " hit" : ""), title: p.name }, p.name),
        active
          ? el("span", { className: "badge" }, "active")
          : d?.named ? el("span", { className: "muted small" }, `Slot ${p.index + 1}`) : "",
        d?.connected
          ? el("button", { className: "ghost small", title: "Switch the mouse to this profile now", onclick: () => applyNow(p.index) }, "Apply")
          : "",
      ),
      el("ul", { className: "chips" }, ...chips,
        more ? el("li", {}, el("button", { className: "more", onclick: () => { expanded.add(id); render(); } }, `+${more} more`)) : "",
        el("li", {}, el("button", { className: "add", onclick: () => openPicker(p.index) }, "+ Attach app")),
      ),
      isDefault ? el("div", { className: "muted small hint" }, "Used for all other apps") : "",
    );
    card.style.setProperty("--accent", p.color || "var(--fg-muted)");
    box.append(card);
  }

  const empty = $("profiles-empty");
  if (q && shown === 0) {
    empty.textContent = `No profiles or apps match "${filterBox.value.trim()}"`;
  } else if (devicesLoaded && !visible.length) {
    empty.textContent = d
      ? "All of this mouse's profiles are hidden in the Keychron Launcher."
      : "Connect your Keychron mouse, then select Reload.";
  }
  empty.hidden = !((q && shown === 0) || (devicesLoaded && !visible.length));
  $("profile-count").textContent = q ? `${shown} of ${visible.length}` : "";
  updateFilterVisibility();
}

function renderDefault() {
  const sel = $<HTMLSelectElement>("default-slot");
  const visible = profiles().filter((p) => !p.hidden);
  sel.disabled = !visible.length;
  sel.replaceChildren(
    el("option", { value: "" }, "Leave unchanged"),
    ...visible.map((p) => el("option", { value: String(p.index) }, p.name)),
  );
  const slot = deviceConfig()?.default_slot;
  sel.value = slot == null ? "" : String(slot);
}

/** The filter appears once the cards no longer fit the window (or while it holds a query). */
function updateFilterVisibility() {
  const wrap = $("filter-wrap");
  const main = document.querySelector("main")!;
  const query = $<HTMLInputElement>("profile-filter").value !== "";
  wrap.hidden = !(query || document.activeElement === $("profile-filter") || main.scrollHeight > main.clientHeight + 1);
}

function clearFilter() {
  $<HTMLInputElement>("profile-filter").value = "";
  render();
}

async function loadDevices() {
  try {
    devices = await invoke<Device[]>("get_devices");
  } catch {
    devices = [];
  }
  devicesLoaded = true;
  // Keep the remembered device if it still exists; otherwise prefer a connected one.
  if (!devices.some((d) => d.key === selected)) {
    selected = (devices.find((d) => d.connected && d.profiles.length) ?? devices.find((d) => d.connected) ?? devices[0])?.key ?? null;
  }
}

/** Full search of all browsers (a second or two; runs in the backend). */
async function searchBrowsers() {
  const btn = $<HTMLButtonElement>("search-again");
  btn.textContent = "Searching…";
  try {
    sources = await invoke<Sources>("load_profiles");
  } finally {
    btn.textContent = "Search again";
  }
}

/** Re-reads a mouse's active slot, DPI and polling rate (they change with the profile). */
async function refreshLive(key: string) {
  const d = devices.find((x) => x.key === key);
  if (!d?.connected) return;
  try {
    const s = await invoke<{ active_slot: number; dpi: number; polling: string; battery: number | null }>("get_device_state", { device: key });
    Object.assign(d, s);
  } catch { /* keep what we have; the next reload corrects it */ }
}

async function applyNow(slot: number) {
  if (!selected) return;
  try {
    await invoke("apply_slot", { device: selected, slot });
  } catch (e) {
    alert(String(e));
  }
  await refreshLive(selected);
  render();
}

function attach(exe: string, path: string | null) {
  const c = editDeviceConfig();
  c.rules = c.rules.filter((r) => r.exe.toLowerCase() !== exe.toLowerCase());
  c.rules.push({ exe, slot: pickerSlot, path });
  $<HTMLDialogElement>("picker").close();
  save();
}

async function openPicker(slot: number) {
  pickerSlot = slot;
  $("picker-target").textContent = profileName(slot);
  const apps = await invoke<AppInfo[]>("running_apps");
  const list = $("picker-list");
  const filter = $<HTMLInputElement>("picker-filter");
  const draw = () => {
    const q = filter.value.toLowerCase();
    list.replaceChildren(
      ...apps
        .filter((a) => !q || a.exe.toLowerCase().includes(q) || a.title.toLowerCase().includes(q))
        .map((a) => {
          const owner = deviceConfig()?.rules.find((r) => r.exe.toLowerCase() === a.exe.toLowerCase());
          return el("li", {},
            el("button", { type: "button", onclick: () => attach(a.exe, a.path) },
              el("strong", {}, a.exe),
              el("span", { className: "muted" }, owner ? ` (now: ${profileName(owner.slot)})` : ""),
              el("div", { className: "muted small" }, a.title),
            ),
          );
        }),
    );
  };
  filter.value = "";
  filter.oninput = draw;
  draw();
  $<HTMLDialogElement>("picker").showModal();
  filter.focus();
}

async function checkUpdate(silent: boolean) {
  const st = $("update-status");
  st.textContent = silent ? "" : "Checking…";
  try {
    pendingUpdate = await check();
    if (pendingUpdate) {
      st.textContent = `Version ${pendingUpdate.version} available`;
      $("install-update").hidden = false;
    } else if (!silent) {
      st.textContent = "Up to date";
    }
  } catch (e) {
    if (!silent) st.textContent = `Update check failed: ${e}`;
  }
}

async function reload() {
  await searchBrowsers();
  await loadDevices();
  render();
}

async function init() {
  config = await invoke<Config>("get_config");
  config.devices ??= {};
  config.browser_dirs ??= [];
  $("version").textContent = await getVersion();
  $<HTMLInputElement>("autostart").checked = await isEnabled().catch(() => false);
  status = await invoke<Status>("get_status");
  // The backend searches at startup; use its latest result instead of searching again.
  sources = await invoke<Sources>("get_sources");

  render();
  await loadDevices();
  render();
  await listen<Sources>("launcher-changed", async (e) => { sources = e.payload; await loadDevices(); render(); });

  await listen<Status>("status", async (e) => {
    const before = status.applied;
    status = e.payload;
    // Mice the watcher just switched: show the new slot at once, then read DPI and polling rate.
    const switched = devices.filter((d) => d.key in status.applied && status.applied[d.key] !== before[d.key]);
    for (const d of switched) d.active_slot = status.applied[d.key];
    render();
    if (switched.length) {
      await Promise.all(switched.map((d) => refreshLive(d.key)));
      render();
    }
  });
  await listen<Record<string, number>>("battery", (e) => {
    for (const d of devices) if (d.key in e.payload) d.battery = e.payload[d.key];
    renderPill();
  });
  await listen<Config>("config-changed", (e) => { config = e.payload; config.devices ??= {}; config.browser_dirs ??= []; render(); });

  $<HTMLInputElement>("enabled").onchange = (e) => { config.enabled = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("auto-update").onchange = (e) => { config.auto_update = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLSelectElement>("default-slot").onchange = (e) => {
    if (!selected) return;
    const v = (e.target as HTMLSelectElement).value;
    editDeviceConfig().default_slot = v === "" ? null : Number(v);
    save();
  };
  $<HTMLInputElement>("autostart").onchange = async (e) => {
    const on = (e.target as HTMLInputElement).checked;
    try { on ? await enable() : await disable(); } catch (err) { alert(String(err)); }
    $<HTMLInputElement>("autostart").checked = await isEnabled().catch(() => false);
  };
  const filter = $<HTMLInputElement>("profile-filter");
  filter.oninput = renderCards;
  filter.onkeydown = (e) => { if (e.key === "Escape") { clearFilter(); filter.blur(); } };
  filter.onblur = updateFilterVisibility;
  window.addEventListener("resize", updateFilterVisibility);
  window.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f" && !$<HTMLDialogElement>("picker").open) {
      e.preventDefault();
      $("filter-wrap").hidden = false;
      filter.focus();
      filter.select();
    }
  });
  $("reload").onclick = reload;
  $("sources-btn").onclick = openBrowsersDialog;
  $("names-note-btn").onclick = openBrowsersDialog;
  $("add-folder").onclick = addFolder;
  $("search-again").onclick = reload;
  $("check-update").onclick = () => checkUpdate(false);
  $("install-update").onclick = async () => {
    if (!pendingUpdate) return;
    $("update-status").textContent = "Downloading…";
    await pendingUpdate.downloadAndInstall();
    await relaunch();
  };
  $("browse").onclick = async () => {
    const file = await open({ multiple: false, directory: false, filters: [{ name: "Programs", extensions: ["exe"] }] });
    if (typeof file === "string") attach(file.split(/[\\/]/).pop()!, file);
  };

  if (config.auto_update) checkUpdate(true);
}

init();
