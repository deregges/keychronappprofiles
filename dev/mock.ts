// Dev-only: fakes the Tauri backend so the UI can be previewed in a browser.
// Open http://localhost:1420/dev/preview.html?n=20 while `npm run dev` runs.
import { mockIPC } from "@tauri-apps/api/mocks";

const n = Number(new URLSearchParams(location.search).get("n") ?? 20);
const names = ["main", "cyberpunk2077", "gta5", "photoshop", "blender", "valorant", "cs2", "office", "figma", "minecraft",
  "elden ring", "vscode", "browser", "davinci", "fortnite", "apex", "cad", "osu", "rocket league", "notes"];
const colors = ["#0D99FF", "#F54242", "#FA8328", "#7F77DD", "#1D9E75", "#D4537E", "#BA7517", "#888780", "#534AB7", "#3B6D11"];
const apps: Record<number, string[]> = {
  1: ["Cyberpunk2077.exe"], 2: ["GTA5.exe", "GTA5_Enhanced.exe"],
  3: ["Photoshop.exe", "Illustrator.exe", "InDesign.exe", "Bridge.exe", "Lightroom.exe", "AfterFX.exe"],
  4: ["blender.exe"], 5: ["VALORANT-Win64-Shipping.exe"], 7: ["EXCEL.EXE", "WINWORD.EXE", "POWERPNT.EXE"],
  12: ["brave.exe", "chrome.exe"], 14: ["FortniteClient-Win64-Shipping.exe"],
};
const profiles = Array.from({ length: n }, (_, i) => ({
  name: names[i % names.length], index: i, color: colors[i % colors.length], icon: "", hidden: false,
}));
let config = {
  enabled: true, default_slot: 0, auto_update: false,
  rules: Object.entries(apps).filter(([s]) => +s < n).flatMap(([s, xs]) => xs.map((exe) => ({ exe, slot: +s }))),
};

mockIPC((cmd, args: any) => {
  switch (cmd) {
    case "get_config": return config;
    case "save_config": config = args.config; return null;
    case "get_status": return { foreground: "Cyberpunk2077.exe", applied_slot: 1, error: null };
    case "load_profiles": return { browser: "Brave (Default)", path: "", device: "875876463", profiles };
    case "mouse_state": return { link_pid: 0xd028, mouse_vpid: 875876463, active_slot: 1, dpi: 8000 };
    case "running_apps": return [{ exe: "steam.exe", path: "C:\\steam.exe", title: "Steam" }];
    case "plugin:app|version": return "0.1.0";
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
