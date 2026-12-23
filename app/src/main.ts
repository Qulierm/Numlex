import * as backend from "./backend.ts";
import type { QueryNeed, Sheet, View } from "./backend.ts";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { el, icon, isMac, isWindows, shortcut } from "./dom.ts";
import { answerText, Editor, rowAt } from "./editor.ts";
import { newId } from "./identity.ts";
import { fadeIn } from "./motion.ts";
import { openMenu, type Item } from "./menu.ts";
import { checkForUpdates, openSettings, showMessage, statisticNames } from "./preferences.ts";
import { openPrintDialog } from "./printing.ts";
import { exportSheet, parseSheetFile, suggestedFilename } from "./sheetfile.ts";
import welcomeIcon from "./welcome.png";
import {
  applyLook,
  defaultSettings,
  environment,
  limits,
  options,
  readSettings,
  type Settings,
  within,
} from "./settings.ts";
import { shortcutKey } from "./shortcuts.ts";
import { changesSince, merge, textChanged } from "./shared.ts";
import { Sidebar } from "./sidebar.ts";
import { setLanguage, t } from "./strings.ts";

const root = document.documentElement;
root.classList.toggle("in-app", backend.inApp);
root.classList.toggle("mac", isMac);
root.classList.toggle("windows", isWindows);
window.addEventListener("pointerdown", () => root.classList.remove("using-keyboard"), true);
window.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  if (["Tab", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(event.key)) {
    root.classList.add("using-keyboard");
  }
}, true);

const { library, issue, ratesFetchedAt, welcome } = await backend.open();
let settings = readSettings(library.settings);
/** The sheets as the store has them, as far as this window knows. */
const known = structuredClone(library);
void backend.setAppIcon(settings.appIcon === "light");
// Before anything is drawn.
setLanguage(settings.language);
void backend.setMenuLabels(menuLabels());
void configureQuick(settings);
if (backend.inApp && settings.updatesAuto) setTimeout(() => void checkForUpdates(true), 2500);
let folder: string | null = null;
let currentView: View | null = null;

function configureQuick(next: Settings) {
  void backend.configureQuick(
    next.quickMenuBarIcon,
    next.quickShortcut,
    next.quickPlacement,
    {
      "quick-open": t("quickMenuOpen"),
      "quick-show": t("quickMenuShowNumlex"),
      "quick-quit": t("quickMenuQuit"),
    },
  ).then((registered) => {
    if (!registered && next.quickShortcut) console.warn("The quick calculator shortcut is unavailable.");
  }).catch((error) => console.error("The quick calculator could not be configured:", error));
}

function menuLabels(): Record<string, string> {
  return {
    "menu-file": t("menuFile"),
    "menu-edit": t("menuEdit"),
    "menu-format": t("menuFormat"),
    "menu-view": t("menuView"),
    "menu-window": t("menuWindow"),
    "new-sheet": t("newSheet"),
    "new-window": t("newWindow"),
    "import-sheet": t("importSheet"),
    "export-sheet": t("exportSheetNLX"),
    "export-pdf": t("exportSheetPDF"),
    "print-sheet": t("printSheet"),
    "settings": t("settings"),
    "delete-sheet": t("deleteSheet"),
    "add-subtotal": t("addSubtotal"),
    "add-grand-total": t("addGrandTotal"),
    "recalculate": t("recalculateDynamic"),
    "minimal-mode": t("minimalModeMenu"),
  };
}
/** Session-only: no sidebar, no floating total. */
let minimalMode = false;

const notebook = document.querySelector<HTMLElement>("#notebook")!;
const announcer = document.querySelector<HTMLElement>("#announcer")!;
const totalTitle = el("span");
const totalValue = el("output");
const chooseStatistic = (event: MouseEvent) => {
  const names = statisticNames();
  const items = options("statistic").map((statistic) => ({
    title: names[statistic],
    isChecked: settings.statistic === statistic,
    run: () => apply({ ...settings, statistic }),
  }));
  openMenu(event, items, totalBar);
};
const totalBar = el("button", {
  class: "total-bar",
  "aria-haspopup": "menu",
  onclick: chooseStatistic,
  oncontextmenu: chooseStatistic,
}, totalTitle, totalValue);
function windowControls(): HTMLElement {
  const win = getCurrentWindow();
  const svg = (paths: string) => {
    const node = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    node.setAttribute("viewBox", "0 0 10 10");
    node.setAttribute("aria-hidden", "true");
    node.innerHTML = paths;
    return node;
  };
  const maxIcon = (maximized: boolean) =>
    maximized
      ? `<path d="M2.5 3.5h5v5h-5zM4 2h4.5v4.5" />`
      : `<rect x="1.5" y="1.5" width="7" height="7" />`;
  const minBtn = el("button", {
    class: "win-btn",
    "aria-label": "Minimize",
    onclick: () => void win.minimize(),
  }, svg(`<line x1="1" y1="5" x2="9" y2="5" />`));
  const maxBtn = el("button", {
    class: "win-btn",
    "aria-label": "Maximize",
    onclick: () => void win.toggleMaximize(),
  }, svg(maxIcon(false)));
  const closeBtn = el("button", {
    class: "win-btn win-close",
    "aria-label": "Close",
    onclick: () => void win.close(),
  }, svg(`<path d="M1.5 1.5l7 7M8.5 1.5l-7 7" />`));
  const syncMax = async () => {
    const maximized = await win.isMaximized().catch(() => false);
    maxBtn.replaceChildren(svg(maxIcon(maximized)));
    maxBtn.setAttribute("aria-label", maximized ? "Restore" : "Maximize");
  };
  void syncMax();
  void win.onResized(() => void syncMax());
  return el("div", { class: "window-controls", role: "group", "aria-label": "Window controls" }, minBtn, maxBtn, closeBtn);
}

const showSidebar = el("button", { class: "tool show-sidebar", onclick: () => toggleSidebar() }, icon("sidebar"));
notebook.append(
  el("div", { class: "title-bar", "data-tauri-drag-region": "" }),
  showSidebar,
  totalBar,
);
if (backend.inApp && isWindows) notebook.append(windowControls());

// Dragging or arrow keys move the edges of the columns; a double click puts
// them back.

const MIN_TEXT = 280;
const [MIN_SIDEBAR] = limits("sidebarWidth");
const [MIN_ANSWERS] = limits("answersWidth");

/** `direction` is 1 when the column grows to the right. */
function edge(key: "sidebarWidth" | "answersWidth", direction: 1 | -1) {
  const [low, high] = limits(key);
  const shown = () => Number(handle.getAttribute("aria-valuenow"));
  const resize = (width: number) => {
    settings = { ...settings, [key]: Math.round(within(width, low, high)) };
    layOut();
    // Not further than it can go now.
    settings = { ...settings, [key]: shown() };
  };
  const handle = el("div", {
    class: `edge ${key === "sidebarWidth" ? "sidebar-edge" : "answers-edge"}`,
    role: "separator",
    tabindex: 0,
    "aria-orientation": "vertical",
    "aria-valuemin": low,
    "aria-valuemax": high,
    onpointerdown: (event: PointerEvent) => {
      if (event.button !== 0) return;
      event.preventDefault();
      handle.setPointerCapture(event.pointerId);
      root.classList.add("resizing");
      const start = shown() - direction * event.clientX;
      const move = (e: PointerEvent) => resize(start + direction * e.clientX);
      handle.addEventListener("pointermove", move);
      handle.addEventListener("lostpointercapture", () => {
        handle.removeEventListener("pointermove", move);
        root.classList.remove("resizing");
        save();
      }, { once: true });
    },
    ondblclick: () => {
      resize(defaultSettings[key]);
      save();
    },
    onkeydown: (event: KeyboardEvent) => {
      const step = { ArrowLeft: -10, ArrowRight: 10 }[event.key];
      if (!step) return;
      event.preventDefault();
      resize(shown() + direction * step);
      save();
    },
  });
  return handle;
}

const sidebarEdge = edge("sidebarWidth", 1);
const answersEdge = edge("answersWidth", -1);
notebook.append(answersEdge);
document.body.append(sidebarEdge);

/** Requests that read or write the sheets go one after another. */
let saving: Promise<unknown> = Promise.resolve();

function inOrder<T>(work: () => Promise<T>): Promise<T> {
  const result = saving.then(work);
  saving = result.catch(() => {});
  return result;
}

const selected = (): Sheet => library.sheets.find((sheet) => sheet.id === library.selected)!;

/** Stores or removes one line's background highlight. */
async function setHighlight(line: number, color: string | null) {
  const sheet = selected();
  const id = editor.lineId(line);
  if (!id) return;
  const highlights = sheet.highlights ?? [];
  const rest = highlights.filter((highlight) => highlight.lineId !== id);
  sheet.highlights = color ? [...rest, { lineId: id, color }] : rest;
  await save();
  await answer();
}

/** Sets this line's decimal places; the entry is keyed by stable line ID. */
async function setRounding(line: number, places: number) {
  const sheet = selected();
  const id = editor.lineId(line);
  if (!id) return;
  const formats = sheet.answerDisplay ?? [];
  const existing = formats.find((format) => format.lineId === id);
  if (existing) existing.decimalPlaces = Math.min(10, Math.max(0, places));
  else formats.push({ lineId: id, decimalPlaces: Math.min(10, Math.max(0, places)) });
  sheet.answerDisplay = formats;
  await save();
  await answer();
}

/** Sets (or clears) this line's notation; null resumes the global notation. */
async function setNotation(line: number, notation: string | null) {
  const sheet = selected();
  const id = editor.lineId(line);
  if (!id) return;
  const formats = sheet.answerDisplay ?? [];
  const at = formats.findIndex((format) => format.lineId === id);
  if (notation) {
    if (at >= 0) formats[at]!.notation = notation;
    else formats.push({ lineId: id, decimalPlaces: settings.decimalPlaces, notation });
  } else if (at >= 0) {
    delete formats[at]!.notation;
    if (formats[at]!.decimalPlaces === settings.decimalPlaces) formats.splice(at, 1);
  }
  sheet.answerDisplay = [...formats];
  await save();
  await answer();
}

/** Removes both overrides of one line. */
async function resetFormatting(line: number) {
  const sheet = selected();
  const id = editor.lineId(line);
  if (!id) return;
  sheet.answerDisplay = (sheet.answerDisplay ?? []).filter((format) => format.lineId !== id);
  await save();
  await answer();
}

async function openNewWindow() {
  try {
    await saving;
    await backend.newWindow();
  } catch (error) {
    console.error("The window could not be opened:", error);
  }
}

async function printSheet() {
  while (isSending) await new Promise((resolve) => setTimeout(resolve, 20));
  await answer();
  const sheet = selected();
  if (!currentView) return;
  await openPrintDialog(sheet, currentView, settings);
}

/** Asks for an .nlx file and appends it to General. */
async function importSheetFile() {
  let file: { name: string; content: string } | null;
  try {
    file = await backend.pickSheetFile();
  } catch {
    showMessage(t("importFailedTitle"), t("importFailedMessage"));
    return;
  }
  if (!file) return;
  const imported = parseSheetFile(file.content);
  if (!imported) {
    showMessage(t("importFailedTitle"), t("importFailedMessage"));
    return;
  }
  const now = Date.now();
  const sheet: Sheet = {
    id: newId(),
    ...imported,
    folder: null,
    createdAt: now,
    modifiedAt: now,
  };
  library.sheets.push(sheet);
  folder = null;
  select(sheet.id);
}

/** Copies sheets and folders from the macOS app into this library. */
async function importFromMac() {
  const imported = await backend.importMacOs();
  const folderIds = new Set(library.folders.map((folder) => folder.id));
  for (const folder of imported.folders) {
    if (!folderIds.has(folder.id)) {
      library.folders.push(folder);
      folderIds.add(folder.id);
    }
  }
  const sheetIds = new Set(library.sheets.map((sheet) => sheet.id));
  let first: Sheet | undefined;
  let count = 0;
  for (const sheet of imported.sheets) {
    if (sheetIds.has(sheet.id)) continue;
    library.sheets.push(sheet);
    sheetIds.add(sheet.id);
    first ??= sheet;
    count++;
  }
  if (!first) return 0;
  folder = first.folder;
  select(first.id);
  return count;
}

/** Saves the selected sheet as a portable .nlx file. */
async function exportSheetFile() {
  const sheet = selected();
  try {
    await backend.saveSheetFile(suggestedFilename(sheet.title), exportSheet(sheet));
  } catch {
    showMessage(t("exportFileErrorTitle"), t("exportFileErrorMessage"));
  }
}

// Requests go one at a time and the newest text wins, so answers never arrive
// out of order.

let isSending = false;
let isStale = false;
let totals: [string, string] = ["", ""];
let answersWidth = settings.answersWidth;

async function answer() {
  if (isSending) {
    isStale = true;
    return;
  }
  isSending = true;
  do {
    isStale = false;
    try {
      await request();
    } catch (error) {
      console.error("No answer:", error);
    }
  } while (isStale);
  isSending = false;
}

const lookupTried = new Map<string, number>();
let lookupBusy = false;

let lookupTimer: ReturnType<typeof setTimeout> | undefined;

/** Half-typed places are not looked up. Swift waits as long. */
function lookUpSoon(view: View) {
  clearTimeout(lookupTimer);
  lookupTimer = setTimeout(() => {
    refreshLookups(view).catch((error) => console.error("No lookup:", error));
  }, 350);
}

async function refreshLookups(view: View) {
  if (lookupBusy) return;
  const now = Date.now();
  const due = (kind: string, need: QueryNeed) => {
    const id = `${kind}:${need.key}`;
    if (!need.stale || now - (lookupTried.get(id) ?? 0) < 60_000) return false;
    lookupTried.set(id, now);
    return true;
  };
  const weatherNeeds = view.weatherQueries.filter((need) => due("weather", need));
  const geoNeeds = view.geoQueries.filter((need) => due("geo", need));
  if (weatherNeeds.length === 0 && geoNeeds.length === 0) return;
  lookupBusy = true;
  try {
    if (weatherNeeds.length > 0) {
      const updates = await Promise.all(weatherNeeds.map(async (need) => {
        try {
          const geocode = await backend.fetchJson(need.geocodeUrl) as {
            results?: { latitude?: unknown; longitude?: unknown }[];
          };
          const place = geocode.results?.[0];
          let forecast: unknown = null;
          if (place && typeof place.latitude === "number" && typeof place.longitude === "number") {
            const url = `https://api.open-meteo.com/v1/forecast?latitude=${place.latitude}&longitude=${place.longitude}&current=temperature_2m,apparent_temperature&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&temperature_unit=celsius&timezone=auto`;
            forecast = await backend.fetchJson(url);
          }
          return { key: need.key, display: need.display, geocode, forecast };
        } catch {
          return { key: need.key, display: need.display, geocode: null, forecast: null };
        }
      }));
      await backend.weather(updates);
    }
    if (geoNeeds.length > 0) {
      const updates = await Promise.all(geoNeeds.map(async (need) => {
        try {
          return { key: need.key, display: need.display, geocode: await backend.fetchJson(need.geocodeUrl) };
        } catch {
          return { key: need.key, display: need.display, geocode: null };
        }
      }));
      await backend.geo(updates);
    }
  } finally {
    lookupBusy = false;
  }
  void answer();
}

/** The name of a sheet without text, which must not keep that of a deleted line. */
function plainTitle(sheet: Sheet): string {
  const base = t("sheet");
  const isPlain = sheet.title.startsWith(`${base} `) && /^\d+$/.test(sheet.title.slice(base.length + 1));
  return isPlain ? sheet.title : `${base} ${library.sheets.indexOf(sheet) + 1}`;
}

async function request() {
  const { sheet, typed, view } = await inOrder(ask);
  const title = view.title ?? plainTitle(sheet);
  if (!sheet.isTitleCustom && title !== sheet.title) {
    sheet.title = title;
    sidebar.show(library, folder, settings.sort);
    // The store names a sheet after its text, but not one without any.
    if (!view.title) save();
  }
  if (isStale) return;
  currentView = view;
  showTotal(view);
  editor.answer(view, typed);
  lookUpSoon(view);
  announce();
}

async function ask() {
  const sheet = selected();
  const typed = editor.typedLines;
  const before = known.sheets.find(({ id }) => id === sheet.id);
  const { content, lineIds, links } = sheet;
  // Text that only stands here is not written: another window may be ahead.
  const modifiedAt = textChanged(before, sheet) ? sheet.modifiedAt : null;
  const view = await backend.edit({
    sheet: sheet.id,
    content,
    lineIds,
    links,
    modifiedAt,
    typed,
    environment: environment(settings),
  });
  if (before && modifiedAt !== null) {
    checkWritten();
    Object.assign(before, { content, lineIds, links, modifiedAt });
    if (!before.isTitleCustom && view.title) before.title = view.title;
  }
  return { sheet, typed, view };
}

function edited() {
  const sheet = selected();
  const content = editor.content;
  const { lineIds, links } = editor.identity;
  if (sheet.content !== content) {
    const hadLines = sheet.content.split("\n").length;
    const wasFirst = library.sheets.every((s) => s.folder !== folder || s.modifiedAt <= sheet.modifiedAt);
    const isRecent = Date.now() - sheet.modifiedAt < 60_000;
    sheet.modifiedAt = Date.now();
    sheet.content = content;
    if (hadLines !== content.split("\n").length || !wasFirst || !isRecent) sidebar.show(library, folder, settings.sort);
  }
  sheet.lineIds = [...lineIds];
  sheet.links = [...links];
  const live = new Set(sheet.lineIds);
  sheet.highlights = (sheet.highlights ?? []).filter((highlight) => live.has(highlight.lineId));
  sheet.answerDisplay = (sheet.answerDisplay ?? []).filter((format) => live.has(format.lineId));
  void answer();
}

function showTotal({ total, shortTotal }: backend.View) {
  totalBar.hidden = !settings.showTotal || total === null;
  const isChanged = totals[0] !== "" && total !== null && totals[0] !== total;
  totals = [total ?? "", shortTotal ?? ""];
  totalValue.title = totals[0];
  fitTotal();
  if (isChanged) fadeIn(totalValue);
}

let totalTitled: boolean | null = null;
let totalMorphTimer: ReturnType<typeof setTimeout> | undefined;

/**
 * A long total loses decimals, then takes the place of its title, then gets
 * smaller. Without the title the bar is only as wide as the number.
 */
function fitTotal() {
  const PADDING = 12;
  const GAP = 8;
  const room = answersWidth - 2 * 8 - 2 * PADDING;
  const [total, short] = totals;
  const titleWidth = totalTitle.scrollWidth;
  const fits = (text: string, isTitled: boolean) => {
    totalValue.textContent = text;
    const title = isTitled ? titleWidth + GAP : 0;
    return title + totalValue.offsetWidth <= room;
  };
  totalValue.style.fontSize = "";
  const isTitled = fits(total, true) || (short !== "" && fits(short, true));
  if (!isTitled && !fits(total, false) && !fits(short || total, false)) {
    const size = Math.floor(settings.fontSize * room / totalValue.offsetWidth);
    totalValue.style.fontSize = `${Math.max(11, size)}px`;
  }
  const valueWidth = totalValue.offsetWidth;
  totalBar.style.setProperty("--total-label-max", `${Math.max(0, room - valueWidth - GAP)}px`);
  if (totalTitled !== null && totalTitled !== isTitled) {
    totalBar.classList.add("morphing");
    clearTimeout(totalMorphTimer);
    totalMorphTimer = setTimeout(() => totalBar.classList.remove("morphing"), 240);
  }
  totalTitled = isTitled;
  totalBar.classList.toggle("untitled", !isTitled);
  totalBar.style.width = `${(isTitled ? room : Math.min(room, valueWidth)) + 2 * PADDING}px`;
}

// The answers stand outside the text, so a screen reader hears the current one.

let announcement: ReturnType<typeof setTimeout> | undefined;

function announce() {
  clearTimeout(announcement);
  announcement = setTimeout(() => {
    const { state } = editor.view;
    announcer.textContent = answerText(rowAt(state, state.doc.lineAt(state.selection.main.head).number));
  }, 700);
}

const editor = new Editor(notebook, {
  edited,
  moved: announce,
  continuesAnswers: () => settings.continueAnswer,
  converted: (text) => (settings.convertOnPaste ? backend.paste(text, environment(settings)) : undefined),
  answerMenu(line, event) {
    const row = rowAt(editor.view.state, line);
    const text = row?.copy ?? row?.text;
    const items: Item[] = [];
    if (row?.literal && (row.isSubtotal || row.isGrandTotal)) {
      items.push({ title: t("convertToNormalLine"), run: () => { editor.convertTotal(line); } });
      items.push({ isSeparator: true });
    }
    if (text) {
      items.push({ title: t("copyAnswer"), run: () => void navigator.clipboard.writeText(text) });
    }
    if (row && row.allowsPrecision) {
      if (items.length > 0) items.push({ isSeparator: true });
      const current = row.overrideDecimalPlaces ?? settings.decimalPlaces;
      items.push({
        slider: {
          value: current,
          min: 0,
          max: 10,
          caption: t("editAnswerFormatting"),
          format: (places) => `${places} dp`,
          onChange: (places) => { void setRounding(line, places); },
        },
      });
    }
    if (row && row.allowsNotation) {
      if (items.length > 0) items.push({ isSeparator: true });
      const choices: [string | null, string, boolean][] = [
        [null, t("formatDefault"), true],
        ["automatic", t("formatAutomatic"), true],
        ["decimal", t("formatDecimal"), true],
        ["scientific", t("formatScientific"), true],
        ["engineering", t("formatEngineering"), true],
      ];
      if (row.allowsFraction) choices.push(["fraction", t("formatFraction"), true]);
      choices.push(["timespan", t("formatTimespan"), true]);
      choices.push(["custom", t("formatCustom"), Boolean(row.allowsCustom)]);
      items.push({
        title: t("numberFormat"),
        items: choices.map(([notation, title, enabled]) => ({
          title,
          isChecked: (row.overrideNotation ?? null) === notation,
          isDisabled: !enabled,
          tooltip: enabled ? undefined : t("customPatternInvalid"),
          run: () => { void setNotation(line, notation); },
        })),
      });
      if (row.overrideDecimalPlaces !== undefined || row.overrideNotation !== undefined) {
        items.push({
          title: t("resetFormatting"),
          icon: "reset",
          run: () => { void resetFormatting(line); },
        });
      }
    }
    if (row) {
      if (items.length > 0) items.push({ isSeparator: true });
      const highlight = (color: string | null) => () => { void setHighlight(line, color); };
      const palette: [string, string][] = [
        ["yellow", "Yellow"], ["orange", "Orange"], ["green", "Green"],
        ["blue", "Blue"], ["purple", "Purple"], ["pink", "Pink"],
      ];
      items.push({
        title: t("highlight"),
        items: [
          { title: t("highlightNone"), isChecked: !row.highlight, run: highlight(null) },
          ...palette.map(([color, name]) => ({
            title: t(`highlight${name}` as "highlightYellow"),
            color: `var(--highlight-${color})`,
            isChecked: row.highlight === color,
            run: highlight(color),
          })),
        ],
      });
    }
    if (items.length > 0) items.push({ isSeparator: true });
    items.push({ title: t("deleteLine"), icon: "trash", isDestructive: true, run: () => editor.deleteLine(line) });
    openMenu(event, items);
  },
});

const save = () => inOrder(async () => {
  library.settings = settings;
  const changes = changesSince(known, library);
  if (!changes) return;
  const saved = structuredClone(library);
  await backend.save(changes);
  Object.assign(known, saved);
  isUnsaved = false;
}).catch(notSaved);

/** The user was told that the disk refuses the sheets. */
let isUnsaved = false;
let writing: ReturnType<typeof setTimeout> | undefined;

function notSaved(error: unknown) {
  console.error("The sheets were not saved:", error);
  // Once until it works again: every change is tried again anyway.
  if (!isUnsaved) showMessage(t("saveFailedTitle"), t("saveFailedMessage"));
  isUnsaved = true;
}

/** Typed text reaches the disk a moment later, so its errors are asked for. */
function checkWritten() {
  clearTimeout(writing);
  writing = setTimeout(() => {
    inOrder(backend.written).then(() => { isUnsaved = false; }, notSaved);
  }, 1000);
}

/** Takes over what other windows changed. */
async function sync() {
  const text = JSON.stringify([selected().content, selected().lineIds, selected().links]);
  await inOrder(async () => {
    const { library: fresh } = await backend.open();
    library.settings = settings;
    const before = library.sheets;
    merge(known, library, fresh);
    Object.assign(known, structuredClone(fresh), { selected: known.selected });
    for (const { id } of before) if (!library.sheets.some((sheet) => sheet.id === id)) editor.forget(id);
    if (folder && !library.folders.some(({ id }) => id === folder)) folder = null;
    if (!selected()) showNext();
  });
  const theirs = readSettings(library.settings);
  if (JSON.stringify(theirs) !== JSON.stringify(settings)) adopt(theirs);
  const { content, lineIds, links } = selected();
  if (JSON.stringify([content, lineIds, links]) !== text) editor.show(selected());
  sidebar.show(library, folder, settings.sort);
  void answer();
}

let syncing: ReturnType<typeof setTimeout> | undefined;

function syncSoon() {
  clearTimeout(syncing);
  syncing = setTimeout(() => {
    sync().catch((error) => console.error("The sheets could not be refreshed:", error));
  }, 100);
}

function changed() {
  sidebar.show(library, folder, settings.sort);
  save();
}

function newSheet(into: string | null) {
  const number = library.sheets.length + 1;
  const now = Date.now();
  const sheet: Sheet = {
    id: newId(),
    title: `${t("sheet")} ${number}`,
    isTitleCustom: false,
    content: settings.newSheetStart === "heading" ? "# " : "",
    lineIds: [newId()],
    links: [],
    folder: into,
    createdAt: now,
    modifiedAt: now,
    highlights: [],
    answerDisplay: [],
  };
  library.sheets.push(sheet);
  folder = into;
  select(sheet.id);
}

function select(id: string) {
  library.selected = id;
  // The engine has to know a new sheet before its first edit.
  changed();
  editor.show(selected());
  fadeIn(editor.view.contentDOM, 160);
  editor.view.focus();
}

const newest = (sheets: Sheet[]) => sheets.reduce((a, b) => (b.modifiedAt > a.modifiedAt ? b : a));

function toggleSidebar() {
  apply({ ...settings, sidebar: !settings.sidebar });
  editor.view.focus();
}

function showSettings() {
  openSettings(() => settings, apply, async (old, next) => {
    const sheet = selected();
    if (!sheet || sheet.content.trim() === "") return [];
    return backend.regionPreview({
      sheet: sheet.id,
      content: sheet.content,
      lineIds: sheet.lineIds,
      links: sheet.links,
      old,
      new: next,
    });
  }, importFromMac);
}

function removeSheet(sheet: Sheet) {
  library.sheets = library.sheets.filter(({ id }) => id !== sheet.id);
  editor.forget(sheet.id);
  if (library.selected !== sheet.id) return changed();
  showNext();
}

/** The selected sheet is gone. */
function showNext() {
  const here = library.sheets.filter((other) => other.folder === folder);
  if (here.length > 0) return select(newest(here).id);
  if (library.sheets.length === 0) return newSheet(null);
  const next = newest(library.sheets);
  folder = next.folder;
  select(next.id);
}

const sidebar = new Sidebar(document.querySelector("#sidebar")!, {
  newSheet,
  select,
  toggleSidebar,
  openSettings: showSettings,
  openAppMenu(event, anchor) {
    const sheet = library.sheets.find((candidate) => candidate.id === library.selected);
    const items: Item[] = [
      { title: t("newSheet"), detail: shortcut("N"), icon: "plusCapsule", run: () => newSheet(folder) },
      { title: t("newWindow"), run: () => void openNewWindow() },
      { isSeparator: true },
      { title: t("importSheet"), detail: shortcut("I"), icon: "importFile", run: () => void importSheetFile() },
      { title: t("exportSheetNLX"), detail: shortcut("E"), run: () => void exportSheetFile() },
      { title: t("exportSheetPDF"), detail: shortcut("P"), run: () => void printSheet() },
      { isSeparator: true },
      { title: t("addSubtotal"), detail: shortcut("T"), run: () => editor.addSubtotal(false) },
      { title: t("addGrandTotal"), detail: isMac ? "⌘⇧T" : "Ctrl+Shift+T", run: () => editor.addSubtotal(true) },
      { title: t("recalculateDynamic"), detail: shortcut("R"), icon: "refresh", run: () => void recalcRandom() },
      { isSeparator: true },
      { title: t("minimalModeMenu"), detail: isMac ? "⌘⇧M" : "Ctrl+Shift+M", isChecked: minimalMode, run: toggleMinimal },
      { isSeparator: true },
      { title: t("settings"), detail: shortcut(","), icon: "gear", run: showSettings },
      ...(sheet ? [
        { isSeparator: true } as Item,
        { title: t("deleteSheet"), detail: shortcut("D"), icon: "trash", isDestructive: true, run: () => removeSheet(sheet) } as Item,
      ] : []),
    ];
    openMenu(event, items, anchor);
  },
  rename(sheet, title) {
    sheet.isTitleCustom = title !== "";
    if (title) sheet.title = title;
    changed();
    void answer();
  },
  move(sheet, into) {
    sheet.folder = into;
    if (sheet.id === library.selected) folder = into;
    changed();
  },
  remove(sheet) {
    removeSheet(sheet);
  },
  showFolder(id) {
    folder = id;
    const here = library.sheets.filter((sheet) => sheet.folder === id);
    if (here.length > 0 && selected().folder !== id) select(newest(here).id);
    else sidebar.show(library, folder, settings.sort);
  },
  newFolder() {
    const created = { id: newId(), title: t("newFolder") };
    library.folders.push(created);
    folder = created.id;
    changed();
    sidebar.rename(created.id);
  },
  renameFolder(renamed, title) {
    if (title) renamed.title = title;
    changed();
  },
  setFolderIcon(updated, iconName) {
    updated.icon = iconName;
    changed();
  },
  removeFolder(removed) {
    for (const sheet of library.sheets) if (sheet.folder === removed.id) sheet.folder = null;
    library.folders = library.folders.filter((other) => other !== removed);
    if (folder === removed.id) folder = null;
    changed();
  },
});

const prefersDark = matchMedia("(prefers-color-scheme: dark)");

function draw() {
  const { appearance, statistic } = settings;
  const shown = {
    ...settings,
    sidebar: settings.sidebar && !minimalMode,
    showTotal: settings.showTotal && !minimalMode,
  };
  root.classList.toggle("minimal-mode", minimalMode);
  applyLook(root, shown, appearance === "auto" ? prefersDark.matches : appearance === "dark");
  answersEdge.setAttribute("aria-label", t("resizeAnswers"));
  sidebarEdge.setAttribute("aria-label", t("resizeSidebar"));
  showSidebar.title = t("showSheets");
  showSidebar.setAttribute("aria-label", t("showSheets"));
  totalTitle.textContent = statisticNames()[statistic];
  totalBar.hidden = minimalMode || !settings.showTotal || totals[0] === "";
  layOut(shown.sidebar);
}

/** The columns as wide as wished, as long as the text keeps its room. */
function layOut(sidebarShown = settings.sidebar && !minimalMode) {
  const sidebarWidth = within(settings.sidebarWidth, MIN_SIDEBAR,
    Math.max(MIN_SIDEBAR, innerWidth - MIN_TEXT - MIN_ANSWERS));
  answersWidth = within(settings.answersWidth, MIN_ANSWERS,
    Math.max(MIN_ANSWERS, innerWidth - MIN_TEXT - (sidebarShown ? sidebarWidth : 0)));
  root.style.setProperty("--sidebar", `${sidebarWidth}px`);
  root.style.setProperty("--answers", `${answersWidth}px`);
  sidebarEdge.setAttribute("aria-valuenow", String(sidebarWidth));
  answersEdge.setAttribute("aria-valuenow", String(answersWidth));
  fitTotal();
  editor.restyled();
}

/** Shows settings chosen here or in another window. */
function adopt(next: Settings) {
  const isTranslated = next.language !== settings.language;
  settings = next;
  if (isTranslated) {
    setLanguage(settings.language);
    editor.rebuild(selected());
  }
  draw();
}

function apply(next: Settings) {
  const previous = settings;
  if (next.appIcon !== previous.appIcon) void backend.setAppIcon(next.appIcon === "light");
  const isTranslated = next.language !== settings.language;
  adopt(next);
  if (isTranslated) void backend.setMenuLabels(menuLabels());
  if (
    isTranslated ||
    previous.quickMenuBarIcon !== next.quickMenuBarIcon ||
    previous.quickShortcut !== next.quickShortcut ||
    previous.quickPlacement !== next.quickPlacement
  ) {
    configureQuick(next);
  }
  changed();
  void answer();
}

async function recalcRandom() {
  await backend.recalc();
  await answer();
}

window.addEventListener("keydown", (event) => {
  if (!(isMac ? event.metaKey : event.ctrlKey) || event.altKey) return;
  if (document.querySelector("dialog[open]")) return;
  const key = shortcutKey(event);
  if (event.shiftKey) {
    if (key === "t") {
      event.preventDefault();
      editor.addSubtotal(true);
    } else if (key === "m") {
      event.preventDefault();
      toggleMinimal();
    }
    return;
  }
  const shortcut = {
    n: () => {
      if (settings.commandN === "window") void openNewWindow();
      else newSheet(folder);
    },
    t: () => editor.addSubtotal(false),
    r: () => void recalcRandom(),
    i: () => void importSheetFile(),
    e: () => void exportSheetFile(),
    p: () => void printSheet(),
    d: () => {
      const sheet = library.sheets.find((sheet) => sheet.id === library.selected);
      if (sheet) removeSheet(sheet);
    },
    ",": showSettings,
    "\\": toggleSidebar,
  }[key];
  if (!shortcut) return;
  event.preventDefault();
  shortcut();
});
// The web view's own menu offers to reload the page.
window.addEventListener("contextmenu", (event) => {
  if (backend.inApp && !(event.target as Element).closest(".cm-content, input")) event.preventDefault();
});
prefersDark.addEventListener("change", draw);
window.addEventListener("focus", syncSoon);
backend.onChange(syncSoon);
window.addEventListener("resize", () => layOut());

function toggleMinimal() {
  minimalMode = !minimalMode;
  draw();
  editor.view.focus();
}

(window as unknown as { __numlexMenu?: (id: string) => void }).__numlexMenu = (id: string) => {
  switch (id) {
    case "new-sheet": newSheet(folder); break;
    case "new-window": void openNewWindow(); break;
    case "import-sheet": void importSheetFile(); break;
    case "export-sheet": void exportSheetFile(); break;
    case "export-pdf": void printSheet(); break;
    case "print-sheet": void printSheet(); break;
    case "settings": showSettings(); break;
    case "delete-sheet": {
      const sheet = library.sheets.find((candidate) => candidate.id === library.selected);
      if (sheet) removeSheet(sheet);
      break;
    }
    case "add-subtotal": editor.addSubtotal(false); break;
    case "add-grand-total": editor.addSubtotal(true); break;
    case "recalculate": void recalcRandom(); break;
    case "minimal-mode": toggleMinimal(); break;
  }
};

draw();
// What is there from the start does not move into place.
requestAnimationFrame(() => root.classList.add("ready"));
if (library.sheets.length === 0) {
  newSheet(null);
} else {
  const last = library.sheets.find((sheet) => sheet.id === library.selected) ?? newest(library.sheets);
  folder = last.folder;
  // An empty sheet is as good as a new one.
  if (settings.launch === "new" && last.content.trim() !== "") newSheet(null);
  else select(last.id);
}
function showWelcome() {
  const overlay = el("div", { class: "welcome", role: "dialog", "aria-modal": "true", "aria-label": "Numlex" },
    el("img", { class: "welcome-icon", src: welcomeIcon, alt: "" }),
    el("p", { class: "welcome-slogan" },
      el("strong", {}, "Think "), "freely.",
      el("br"),
      "We’ll do the ", el("strong", {}, "math.")),
    el("button", {
      class: "button primary welcome-start",
      onclick: () => {
        void backend.welcomeDone();
        overlay.classList.add("closing");
        setTimeout(() => {
          overlay.remove();
          editor.view.focus();
        }, 220);
      },
    }, el("span", {}, t("welcomeGetStarted")), icon("arrowRight")),
  );
  document.body.append(overlay);
  overlay.querySelector<HTMLButtonElement>(".welcome-start")?.focus();
}

if (welcome) showWelcome();

if (issue?.kind === "recovered") {
  showMessage(t("recoveredTitle"), t("recoveredMessage").replace("{file}", issue.backup));
} else if (issue) {
  showMessage(t("unreadableTitle"), t("unreadableMessage"));
}
backend.keepRatesFresh(ratesFetchedAt, () => void answer());
