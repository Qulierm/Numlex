// The small always-on-top window: one line in, syntax colors and the answer as it is typed.
import "./style.css";
import * as backend from "./backend.ts";
import type { Row } from "./backend.ts";
import { applyLook, environment, readSettings } from "./settings.ts";
import { el } from "./dom.ts";
import { setLanguage, t } from "./strings.ts";

const holder = document.querySelector<HTMLElement>("#quick")!;
const highlight = el("div", { class: "quick-highlight", "aria-hidden": "true" });
const input = el("input", {
  class: "quick-input",
  type: "text",
  spellcheck: "false",
  autocorrect: "off",
  autocomplete: "off",
  "aria-label": t("quickPlaceholder"),
});
input.placeholder = t("quickPlaceholder");
const field = el("div", { class: "quick-field" }, highlight, input);
const answer = el("div", {
  class: "quick-answer",
  role: "status",
  "aria-live": "polite",
});
holder.append(field, answer);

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
const isReduced = matchMedia("(prefers-reduced-motion: reduce)");
let timer: number | undefined;
let copyText: string | null = null;
let requestNumber = 0;
let shownAnswer = "";
let lastSpansText = "";
let lastSpans: Row["spans"] = [];
let dragging = false;
let dragStartX = 0;
let dragStartY = 0;
let dragInFlight = false;
let pendingDrag: [number, number] | null = null;

function guideColor(): string {
  return getComputedStyle(root).getPropertyValue("--accent").trim() || "#99ceff";
}

function flushDrag() {
  if (dragInFlight || !pendingDrag) return;
  const [dx, dy] = pendingDrag;
  pendingDrag = null;
  dragInFlight = true;
  void backend.moveQuickDrag(dx, dy, guideColor()).finally(() => {
    dragInFlight = false;
    if (dragging && pendingDrag) flushDrag();
  });
}

function endDrag() {
  if (!dragging) return;
  dragging = false;
  pendingDrag = null;
  void backend.endQuickDrag();
}

holder.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || event.target === input) return;
  event.preventDefault();
  dragging = true;
  dragStartX = event.screenX;
  dragStartY = event.screenY;
  pendingDrag = null;
  holder.setPointerCapture(event.pointerId);
  void backend.beginQuickDrag();
});

holder.addEventListener("pointermove", (event) => {
  if (!dragging) return;
  pendingDrag = [event.screenX - dragStartX, event.screenY - dragStartY];
  flushDrag();
});

holder.addEventListener("pointerup", (event) => {
  if (holder.hasPointerCapture(event.pointerId)) holder.releasePointerCapture(event.pointerId);
  endDrag();
  input.focus();
});

holder.addEventListener("pointercancel", endDrag);

function savedInput(): string {
  try {
    return localStorage.getItem(KEEP_KEY) ?? "";
  } catch {
    return "";
  }
}

function syncScroll() {
  highlight.scrollLeft = input.scrollLeft;
}

/** Paints the input overlay using the same rules as Swift's `QuickInputTextView.paint`. */
function paint(text: string, spans: Row["spans"]) {
  highlight.replaceChildren();
  if (!text) return;
  if (text.startsWith("// ")) {
    highlight.append(el("span", { class: "comment" }, text));
    return;
  }
  if (text.startsWith("#")) {
    highlight.append(el("span", { class: "heading-marker" }, "#"));
    if (text.length > 1) highlight.append(el("span", { class: "heading" }, text.slice(1)));
    return;
  }
  const ordered = [...spans].sort((a, b) => a[1] - b[1]);
  const parts: (Node | string)[] = [];
  let at = 0;
  for (const [role, start, end] of ordered) {
    if (start < at || end <= start || end > text.length) continue;
    if (start > at) parts.push(text.slice(at, start));
    parts.push(el("span", { class: role }, text.slice(start, end)));
    at = end;
  }
  if (at < text.length) parts.push(text.slice(at));
  highlight.append(...parts);
  syncScroll();
}

function showAnswer(next: string, isStatus: boolean, animated: boolean) {
  answer.classList.toggle("status", isStatus);
  if (next === shownAnswer) return;
  const previous = shownAnswer;
  shownAnswer = next;
  answer.textContent = next;
  if (!animated || isReduced.matches || next === "") return;
  if (previous === "") {
    answer.animate(
      [
        { opacity: 0, transform: "translateY(4px)" },
        { opacity: 1, transform: "translateY(0)" },
      ],
      { duration: 180, easing: "cubic-bezier(0.33, 1, 0.68, 1)" },
    );
  } else {
    answer.animate([{ opacity: 0.45 }, { opacity: 1 }], { duration: 120, easing: "ease-out" });
  }
}

async function calculate(animated = true) {
  const value = input.value;
  const number = ++requestNumber;
  if (value.trim() === "") {
    lastSpansText = value;
    lastSpans = [];
    paint(value, []);
    showAnswer("", false, animated);
    copyText = null;
    return;
  }
  try {
    const row = await backend.quick(value, environment(settings));
    if (number !== requestNumber) return;
    const spans = row?.spans ?? [];
    lastSpansText = value;
    lastSpans = spans;
    paint(value, spans);
    if (!row) {
      showAnswer("", false, animated);
      copyText = null;
    } else if (row.note) {
      showAnswer(row.note.kind === "ratesUnavailable" ? t("ratesUnavailable") : "", true, animated);
      copyText = null;
    } else {
      const text = row.text ?? row.copy ?? "";
      showAnswer(text, false, animated);
      copyText = row.copy ?? row.text ?? null;
    }
  } catch (error) {
    if (number === requestNumber) {
      showAnswer("", false, animated);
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
  // Keep overlay text synced immediately before the async evaluation returns.
  paint(input.value, input.value === lastSpansText ? lastSpans : []);
  window.clearTimeout(timer);
  timer = window.setTimeout(() => void calculate(true), 20);
});
input.addEventListener("scroll", syncScroll);
input.addEventListener("keyup", syncScroll);
input.addEventListener("pointerup", syncScroll);

input.addEventListener("keydown", async (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    await hide();
  } else if (event.key === "Enter") {
    event.preventDefault();
    if (copyText === null) {
      if (!isReduced.matches) {
        answer.animate(
          [
            { transform: "translateX(0)" },
            { transform: "translateX(-6px)" },
            { transform: "translateX(6px)" },
            { transform: "translateX(-4px)" },
            { transform: "translateX(4px)" },
            { transform: "translateX(0)" },
          ],
          { duration: 280 },
        );
      }
      return;
    }
    try { await navigator.clipboard.writeText(copyText); } catch (error) { console.error("Copy failed:", error); }
    await hide();
  }
});

window.addEventListener("blur", () => {
  if (dragging) return;
  void hide();
});

(window as unknown as { __quickOpened?: () => Promise<void> }).__quickOpened = async () => {
  await refreshSettings();
  if (!settings.quickKeepInput) input.value = "";
  else if (input.value === "") input.value = savedInput();
  paint(input.value, input.value === lastSpansText ? lastSpans : []);
  input.focus();
  input.select();
  requestAnimationFrame(syncScroll);
  void calculate(false);
};

input.value = settings.quickKeepInput ? savedInput() : "";
paint(input.value, []);
window.addEventListener("focus", () => {
  input.focus();
  input.select();
  requestAnimationFrame(syncScroll);
});
input.focus();
void calculate(false);
