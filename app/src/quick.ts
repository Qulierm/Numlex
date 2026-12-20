// The small always-on-top window: one line in, the answer as it is typed.
import "./style.css";
import * as backend from "./backend.ts";
import { applyLook, environment, readSettings } from "./settings.ts";
import { el } from "./dom.ts";
import { setLanguage, t } from "./strings.ts";

const holder = document.querySelector<HTMLElement>("#quick")!;
const drag = el("div", { class: "quick-drag", "data-tauri-drag-region": "" });
const input = el("input", {
  class: "quick-input",
  type: "text",
  spellcheck: "false",
  autocorrect: "off",
  autocomplete: "off",
  "aria-label": t("quickPlaceholder"),
});
input.placeholder = t("quickPlaceholder");
const answer = el("div", { class: "quick-answer", role: "status", "aria-live": "polite" });
holder.append(drag, input, answer);

const { library } = await backend.open();
let settings = readSettings(library.settings);
const root = document.documentElement;
const dark = matchMedia("(prefers-color-scheme: dark)");
const applyTheme = () =>
  applyLook(root, settings, settings.appearance === "auto" ? dark.matches : settings.appearance === "dark");
dark.addEventListener("change", applyTheme);
setLanguage(settings.language);
applyTheme();
input.placeholder = t("quickPlaceholder");
input.setAttribute("aria-label", t("quickPlaceholder"));

const KEEP_KEY = "numlex.quick.input";
let timer: number | undefined;
let copyText: string | null = null;
let requestNumber = 0;

function savedInput(): string {
  try {
    return localStorage.getItem(KEEP_KEY) ?? "";
  } catch {
    return "";
  }
}

async function calculate() {
  const value = input.value;
  const number = ++requestNumber;
  if (value.trim() === "") {
    answer.textContent = "";
    copyText = null;
    return;
  }
  try {
    const row = await backend.quick(value, environment(settings));
    if (number !== requestNumber) return;
    if (!row) {
      answer.textContent = "";
      copyText = null;
    } else if (row.note) {
      answer.textContent = row.note.kind === "ratesUnavailable" ? t("ratesUnavailable") : "";
      copyText = null;
    } else {
      const text = row.text ?? row.copy ?? "";
      answer.textContent = text;
      copyText = row.copy ?? row.text ?? null;
    }
  } catch (error) {
    if (number === requestNumber) {
      answer.textContent = "";
      copyText = null;
    }
    console.error("Quick calculation failed:", error);
  }
}

async function refreshSettings() {
  try {
    const fresh = await backend.open();
    settings = readSettings(fresh.library.settings);
    setLanguage(settings.language);
    applyTheme();
    input.placeholder = t("quickPlaceholder");
    input.setAttribute("aria-label", t("quickPlaceholder"));
  } catch {
    // Keep the settings from the first load.
  }
}

async function hide() {
  if (settings.quickKeepInput) {
    try { localStorage.setItem(KEEP_KEY, input.value); } catch { /* storage may be off */ }
  } else {
    try { localStorage.removeItem(KEEP_KEY); } catch { /* storage may be off */ }
  }
  await backend.hideQuick();
}

input.addEventListener("input", () => {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => void calculate(), 60);
});

input.addEventListener("keydown", async (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    await hide();
  } else if (event.key === "Enter") {
    event.preventDefault();
    if (copyText === null) {
      answer.animate([{ transform: "translateX(-4px)" }, { transform: "translateX(4px)" }, { transform: "translateX(0)" }], { duration: 180 });
      return;
    }
    try { await navigator.clipboard.writeText(copyText); } catch (error) { console.error("Copy failed:", error); }
    await hide();
  }
});

window.addEventListener("blur", () => {
  void hide();
});

(window as unknown as { __quickOpened?: () => Promise<void> }).__quickOpened = async () => {
  await refreshSettings();
  if (!settings.quickKeepInput) input.value = "";
  else if (input.value === "") input.value = savedInput();
  input.focus();
  input.select();
  void calculate();
};

input.value = settings.quickKeepInput ? savedInput() : "";
window.addEventListener("focus", () => {
  input.focus();
  input.select();
});
input.focus();
void calculate();
