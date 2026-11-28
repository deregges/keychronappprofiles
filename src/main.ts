import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { enable, disable, isEnabled } from "@tauri-apps/plugin-autostart";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { open } from "@tauri-apps/plugin-dialog";

type Rule = { exe: string; slot: number; path?: string | null };
type Config = { enabled: boolean; default_slot: number | null; rules: Rule[]; auto_update: boolean };
type Status = { foreground: string | null; applied_slot: number | null; error: string | null };
type Profile = { name: string; index: number; color: string; icon: string; hidden: boolean };
type Profiles = { browser: string; path: string; device: string | null; profiles: Profile[] };

/** Cards with more apps than this show the first (MAX_CHIPS - 1) and a "+N more" chip. */
const MAX_CHIPS = 4;
type MouseState = { link_pid: number; mouse_vpid: number | null; active_slot: number; dpi: number };
type AppInfo = { exe: string; path: string; title: string };

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

let config: Config;
let profiles: Profile[] = [];
let mouse: MouseState | null = null;
let pendingUpdate: Update | null = null;
let pickerSlot = 0;
/** Profiles whose "+N more" chip was expanded. */
const expanded = new Set<number>();

const profileName = (slot: number | null) =>
  slot == null ? "unchanged" : profiles.find((p) => p.index === slot)?.name ?? `Slot ${slot + 1}`;

async function save() {
  await invoke("save_config", { config });
  render();
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]) {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

function render() {
  renderMouse();
  $<HTMLInputElement>("enabled").checked = config.enabled;
  $<HTMLInputElement>("auto-update").checked = config.auto_update;

  const visible = profiles.filter((p) => !p.hidden);
  const filterBox = $<HTMLInputElement>("profile-filter");
  const q = filterBox.value.trim().toLowerCase();
  const has = (s: string) => q !== "" && s.toLowerCase().includes(q);

  const box = $("profiles");
  box.replaceChildren();
  let shown = 0;
  for (const p of visible) {
    const rules = config.rules.filter((r) => r.slot === p.index);
    const nameHit = has(p.name);
    const appHit = rules.some((r) => has(r.exe));
    if (q && !nameHit && !appHit) continue;
    shown++;
    const active = mouse?.active_slot === p.index;
    const isDefault = config.default_slot === p.index;

    // Long lists collapse behind "+N more" unless expanded or the filter matched an app.
    const all = expanded.has(p.index) || appHit || rules.length <= MAX_CHIPS;
    const visibleRules = all ? rules : rules.slice(0, MAX_CHIPS - 1);
    const more = rules.length - visibleRules.length;
    const chips = visibleRules.map((r) =>
      el("li", { className: "chip" + (has(r.exe) ? " hit" : ""), title: r.path ?? r.exe },
        el("span", { className: "name" }, r.exe),
        el("button", { className: "x", title: "Detach", onclick: () => { config.rules = config.rules.filter((x) => x !== r); save(); } }, "×"),
      ),
    );
    const card = el("article", { className: "card profile" + (active ? " active" : "") },
      el("div", { className: "head" },
        el("span", { className: "dot" }),
        el("span", { className: "title" + (nameHit ? " hit" : ""), title: p.name }, p.name),
        active ? el("span", { className: "badge" }, "active") : el("span", { className: "muted small" }, `Slot ${p.index + 1}`),
        el("button", { className: "ghost small", title: "Switch the mouse to this profile now", onclick: () => applyNow(p.index) }, "Apply"),
      ),
      el("ul", { className: "chips" }, ...chips,
        more ? el("li", {}, el("button", { className: "more", onclick: () => { expanded.add(p.index); render(); } }, `+${more} more`)) : "",
        el("li", {}, el("button", { className: "add", onclick: () => openPicker(p.index) }, "+ Attach app")),
      ),
      isDefault ? el("div", { className: "muted small hint" }, "Used for all other apps") : "",
    );
    card.style.setProperty("--accent", p.color || "var(--fg-muted)");
    box.append(card);
  }

  const empty = $("profiles-empty");
  empty.hidden = shown > 0 || visible.length === 0;
  empty.textContent = `No profiles or apps match "${filterBox.value.trim()}"`;
  $("profile-count").textContent = q ? `${shown} of ${visible.length}` : "";
  updateFilterVisibility();

  const sel = $<HTMLSelectElement>("default-slot");
  sel.replaceChildren(
    el("option", { value: "" }, "Leave unchanged"),
    ...profiles.filter((p) => !p.hidden).map((p) => el("option", { value: String(p.index) }, p.name)),
  );
  sel.value = config.default_slot == null ? "" : String(config.default_slot);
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

function renderStatus(s: Status) {
  $("fg").textContent = s.foreground ?? "–";
  $("applied").textContent = s.applied_slot == null ? "–" : profileName(s.applied_slot);
  const e = $("err");
  e.hidden = !s.error;
  e.textContent = s.error ?? "";
}

let mouseError = "Looking for mouse…";

function renderMouse() {
  const pill = $("mouse");
  if (mouse) {
    pill.textContent = `Connected · ${profileName(mouse.active_slot)} · ${mouse.dpi} DPI`;
    pill.className = "pill ok";
  } else {
    pill.textContent = mouseError;
    pill.className = "pill warn";
  }
}

async function refreshMouse() {
  try {
    mouse = await invoke<MouseState>("mouse_state");
  } catch (e) {
    mouse = null;
    mouseError = String(e);
  }
  renderMouse();
}

async function loadProfiles() {
  const errBox = $("profiles-error");
  try {
    const src = await invoke<Profiles>("load_profiles");
    profiles = src.profiles;
    $("source").textContent = src.browser;
    $("source").title = src.path;
    errBox.hidden = true;
  } catch (e) {
    profiles = [];
    errBox.textContent = String(e);
    errBox.hidden = false;
    $("source").textContent = "not found";
  }
}

async function applyNow(slot: number) {
  try {
    await invoke("apply_slot", { slot });
  } catch (e) {
    alert(String(e));
  }
  await refreshMouse();
  render();
}

function attach(exe: string, path: string | null) {
  config.rules = config.rules.filter((r) => r.exe.toLowerCase() !== exe.toLowerCase());
  config.rules.push({ exe, slot: pickerSlot, path });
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
          const owner = config.rules.find((r) => r.exe.toLowerCase() === a.exe.toLowerCase());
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

async function init() {
  config = await invoke<Config>("get_config");
  $("version").textContent = await getVersion();
  $<HTMLInputElement>("autostart").checked = await isEnabled().catch(() => false);

  await refreshMouse();
  await loadProfiles();
  render();
  renderStatus(await invoke<Status>("get_status"));

  await listen<Status>("status", (e) => { renderStatus(e.payload); refreshMouse().then(render); });
  await listen<Config>("config-changed", (e) => { config = e.payload; render(); });

  $<HTMLInputElement>("enabled").onchange = (e) => { config.enabled = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("auto-update").onchange = (e) => { config.auto_update = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLSelectElement>("default-slot").onchange = (e) => {
    const v = (e.target as HTMLSelectElement).value;
    config.default_slot = v === "" ? null : Number(v);
    save();
  };
  $<HTMLInputElement>("autostart").onchange = async (e) => {
    const on = (e.target as HTMLInputElement).checked;
    try { on ? await enable() : await disable(); } catch (err) { alert(String(err)); }
    $<HTMLInputElement>("autostart").checked = await isEnabled().catch(() => false);
  };
  const filter = $<HTMLInputElement>("profile-filter");
  filter.oninput = render;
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
  $("reload").onclick = async () => { await refreshMouse(); await loadProfiles(); render(); };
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
