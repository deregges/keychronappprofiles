// Dev-only: fakes the Tauri backend so the UI can be previewed in a browser.
// Open http://localhost:1420/dev/preview.html?n=20 while `npm run dev` runs.
//   n       profile count for the first mouse (default 20)
//   single  only one mouse
//   dialog  open a dialog after loading: "picker" (attach app to gta5) or "browsers"
import { mockIPC } from "@tauri-apps/api/mocks";
import pkg from "../package.json";

const params = new URLSearchParams(location.search);
const n = Number(params.get("n") ?? 20);
const names = ["main", "cyberpunk2077", "gta5", "photoshop", "blender", "valorant", "cs2", "office", "figma", "minecraft",
  "elden ring", "vscode", "browser", "davinci", "fortnite", "apex", "cad", "osu", "rocket league", "notes"];
const colors = ["#0D99FF", "#F54242", "#FA8328", "#7F77DD", "#1D9E75", "#D4537E", "#BA7517", "#888780", "#534AB7", "#3B6D11"];
const apps: Record<number, string[]> = {
  1: ["Cyberpunk2077.exe"], 2: ["GTA5.exe", "GTA5_Enhanced.exe"],
  3: ["Photoshop.exe", "Illustrator.exe", "InDesign.exe", "Bridge.exe", "Lightroom.exe", "AfterFX.exe"],
  4: ["blender.exe"], 5: ["VALORANT-Win64-Shipping.exe"], 7: ["EXCEL.EXE", "WINWORD.EXE", "POWERPNT.EXE"],
  12: ["brave.exe", "chrome.exe"], 14: ["FortniteClient-Win64-Shipping.exe"],
};
const mk = (count: number, offset = 0) => Array.from({ length: count }, (_, i) => ({
  name: names[(i + offset) % names.length], index: i, color: colors[(i + offset) % colors.length], icon: "", hidden: false,
}));

const slots = Array.from({ length: 5 }, (_, i) => ({ name: `Slot ${i + 1}`, index: i, color: "", icon: "", hidden: false }));
const devices = [
  { key: "875876463", name: "Mouse D06F via Keychron Ultra-Link 8K", connected: true, wired: false, active_slot: 1, dpi: 8000, polling: "8000 Hz", battery: 66, profiles: mk(n), named: true },
  { key: "875876400", name: "Mouse D030", connected: false, wired: false, active_slot: null, dpi: null, polling: null, battery: null, profiles: mk(4, 8), named: true },
  { key: "875876500", name: "Keychron M3 (cable)", connected: true, wired: true, active_slot: 0, dpi: 1600, polling: "1000 Hz", battery: null, profiles: slots, named: false },
].slice(0, params.has("single") ? 1 : 3);
const sources = {
  searched: 32,
  sources: [
    { label: "Brave · Default", path: "C:\\Users\\me\\AppData\\Local\\BraveSoftware\\Brave-Browser\\User Data\\Default\\Local Storage\\leveldb", devices: ["875876463", "875876400"] },
    { label: "Vivaldi · Default", path: "D:\\Portable\\Vivaldi\\User Data\\Default\\Local Storage\\leveldb", devices: [] },
  ],
};

let config = {
  enabled: true, auto_update: false, browser_dirs: ["D:\\Portable\\Vivaldi\\User Data"],
  devices: {
    "875876463": {
      default_slot: 0,
      rules: Object.entries(apps).filter(([s]) => +s < n).flatMap(([s, xs]) => xs.map((exe) => ({ exe, slot: +s }))),
    },
    "875876400": { default_slot: null, rules: [{ exe: "figma.exe", slot: 0 }] },
  },
};

mockIPC((cmd, args: any) => {
  switch (cmd) {
    case "get_config": return config;
    case "save_config": config = args.config; return null;
    case "get_status": return { foreground: "Cyberpunk2077.exe", applied: { "875876463": 1 }, error: null };
    case "load_profiles": case "get_sources": return sources;
    case "add_browser_dir":
      if (/empty/i.test(args.path)) throw "No Keychron Launcher data in that folder.";
      config.browser_dirs.push(args.path); return config;
    case "remove_browser_dir": config.browser_dirs = config.browser_dirs.filter((d) => d !== args.path); return config;
    case "plugin:dialog|open": return "E:\\empty-folder";
    case "get_devices": return devices;
    case "apply_slot": return null;
    case "get_device_state": return { active_slot: 2, dpi: 4800, polling: "500 Hz", battery: 66 };
    case "running_apps": return [
      { exe: "brave.exe", path: "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe", title: "Keychron Launcher" },
      { exe: "Code.exe", path: "C:\\Users\\me\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe", title: "main.ts - keychronappprofiles" },
      { exe: "Discord.exe", path: "C:\\Users\\me\\AppData\\Local\\Discord\\Discord.exe", title: "Discord" },
      { exe: "GTA5_Enhanced.exe", path: "D:\\Games\\GTA V\\GTA5_Enhanced.exe", title: "Grand Theft Auto V" },
      { exe: "RDR2.exe", path: "D:\\Games\\Red Dead Redemption 2\\RDR2.exe", title: "Red Dead Redemption 2" },
      { exe: "steam.exe", path: "C:\\Program Files (x86)\\Steam\\steam.exe", title: "Steam" },
    ];
    case "plugin:app|version": return pkg.version;
    case "plugin:autostart|is_enabled": return true;
    case "plugin:event|listen": return 1;
    default: return null;
  }
});

// Reuse the real page's markup and styles instead of keeping a copy in sync.
const page = new DOMParser().parseFromString(await (await fetch("/index.html")).text(), "text/html");
page.querySelectorAll("script").forEach((s) => s.remove());
document.head.append(...page.head.querySelectorAll("link[rel=stylesheet]"));
document.body.replaceChildren(...page.body.childNodes);

await import("../src/main.ts");

// For screenshots: open a dialog once the UI has rendered.
const dialog = params.get("dialog");
if (dialog) {
  setTimeout(() => {
    if (dialog === "picker") (document.querySelectorAll<HTMLButtonElement>(".profile .add")[4])?.click();
    if (dialog === "browsers") {
      document.getElementById("sources-btn")?.click();
      (document.activeElement as HTMLElement | null)?.blur(); // no focus ring in screenshots
    }
  }, 400);
}
