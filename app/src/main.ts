import * as backend from "./backend.ts";
import type { Sheet } from "./backend.ts";
import { el, icon, isMac } from "./dom.ts";
import { answerText, Editor, rowAt } from "./editor.ts";
import { newId } from "./identity.ts";
import { openMenu } from "./menu.ts";
import {
  environment,
  MAX_ANSWERS,
  MIN_ANSWERS,
  openSettings,
  readSettings,
  type Settings,
  showMessage,
} from "./settings.ts";
import { Sidebar } from "./sidebar.ts";
import { setLanguage, t } from "./strings.ts";

const root = document.documentElement;
root.classList.toggle("in-app", backend.inApp);
root.classList.toggle("mac", isMac);

const { library, issue, ratesFetchedAt } = await backend.open();
let settings = readSettings(library.settings);
let folder: string | null = null;

const notebook = document.querySelector<HTMLElement>("#notebook")!;
const announcer = document.querySelector<HTMLElement>("#announcer")!;
const totalTitle = el("span");
const totalValue = el("output");
const totalBar = el("div", { class: "total-bar" }, totalTitle, totalValue);
const handle = el("div", {
  class: "resize-handle",
  role: "separator",
  tabindex: 0,
  "aria-orientation": "vertical",
  "aria-valuemin": MIN_ANSWERS,
  "aria-valuemax": MAX_ANSWERS,
});
const showSidebar = el("button", { class: "tool show-sidebar", onclick: () => toggleSidebar() }, icon("sidebar"));
notebook.append(el("div", { class: "title-strip", "data-tauri-drag-region": "" }), showSidebar);

const selected = (): Sheet => library.sheets.find((sheet) => sheet.id === library.selected)!;

// Requests go one at a time and the newest text wins, so answers never arrive
// out of order.

let isSending = false;
let isStale = false;
let isModified = false;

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

async function request() {
  const sheet = selected();
  const { content, lineIds, links } = sheet;
  const modifiedAt = isModified ? sheet.modifiedAt : null;
  isModified = false;
  const view = await backend.edit({
    sheet: sheet.id,
    content,
    lineIds,
    links,
    modifiedAt,
    environment: environment(settings),
  });
  if (!sheet.isTitleCustom && view.title && view.title !== sheet.title) {
    sheet.title = view.title;
    sidebar.show(library, folder);
  }
  if (isStale) return;
  editor.answer(view);
  showSum(view.sum);
  announce();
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
    isModified = true;
    sheet.content = content;
    if (hadLines !== content.split("\n").length || !wasFirst || !isRecent) sidebar.show(library, folder);
  }
  sheet.lineIds = [...lineIds];
  sheet.links = [...links];
  void answer();
}

function showSum(sum: string | null) {
  totalBar.hidden = !settings.showTotal || sum === null;
  totalValue.textContent = totalValue.title = sum ?? "";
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
  answerMenu(line, event) {
    const row = rowAt(editor.view.state, line);
    const text = row?.copy ?? row?.text;
    const remove = { title: t("deleteLine"), isDestructive: true, run: () => editor.deleteLine(line) };
    const copy = { title: t("copyAnswer"), run: () => void navigator.clipboard.writeText(text ?? "") };
    openMenu(event, text ? [copy, remove] : [remove]);
  },
});

const save = () => {
  library.settings = settings;
  backend.save(library).catch((error) => console.error("The sheets were not saved:", error));
};

function changed() {
  sidebar.show(library, folder);
  save();
}

function newSheet(into: string | null) {
  const number = library.sheets.length + 1;
  const now = Date.now();
  const sheet: Sheet = {
    id: newId(),
    title: `${t("sheet")} ${number}`,
    isTitleCustom: false,
    content: "",
    lineIds: [newId()],
    links: [],
    folder: into,
    createdAt: now,
    modifiedAt: now,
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
  editor.view.focus();
}

const newest = (sheets: Sheet[]) => sheets.reduce((a, b) => (b.modifiedAt > a.modifiedAt ? b : a));

function toggleSidebar() {
  apply({ ...settings, sidebar: !settings.sidebar });
  editor.view.focus();
}

const sidebar = new Sidebar(document.querySelector("#sidebar")!, {
  newSheet,
  select,
  toggleSidebar,
  openSettings: () => openSettings(settings, apply),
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
    const at = library.sheets.indexOf(sheet);
    library.sheets.splice(at, 1);
    editor.forget(sheet.id);
    if (library.selected !== sheet.id) return changed();
    const here = library.sheets.filter((other) => other.folder === folder);
    if (here.length > 0) return select(newest(here).id);
    if (library.sheets.length === 0) return newSheet(null);
    const next = newest(library.sheets);
    folder = next.folder;
    select(next.id);
  },
  showFolder(id) {
    folder = id;
    const here = library.sheets.filter((sheet) => sheet.folder === id);
    if (here.length > 0 && selected().folder !== id) select(newest(here).id);
    else sidebar.show(library, folder);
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
  removeFolder(removed) {
    for (const sheet of library.sheets) if (sheet.folder === removed.id) sheet.folder = null;
    library.folders = library.folders.filter((other) => other !== removed);
    if (folder === removed.id) folder = null;
    changed();
  },
});

const prefersDark = matchMedia("(prefers-color-scheme: dark)");

function draw() {
  const { appearance, fontSize, answersWidth } = settings;
  const isDark = appearance === "auto" ? prefersDark.matches : appearance === "dark";
  root.dataset.theme = isDark ? "dark" : "light";
  root.style.setProperty("--font-size", `${fontSize}px`);
  root.style.setProperty("--answers", `${answersWidth}px`);
  root.classList.toggle("no-sidebar", !settings.sidebar);
  root.classList.toggle("no-line-numbers", !settings.lineNumbers);
  handle.setAttribute("aria-valuenow", String(answersWidth));
  handle.setAttribute("aria-label", t("resizeAnswers"));
  showSidebar.title = t("showSheets");
  showSidebar.setAttribute("aria-label", t("showSheets"));
  totalTitle.textContent = t("total");
  editor.view.requestMeasure();
}

function apply(next: Settings) {
  const isTranslated = next.language !== settings.language;
  settings = next;
  if (isTranslated) {
    setLanguage(settings.language);
    editor.rebuild(selected());
  }
  draw();
  changed();
  void answer();
}

// Dragging or arrow keys set the width of the answers; the text keeps 280 px.

function resize(width: number, isDone: boolean) {
  const room = Math.max(MIN_ANSWERS, notebook.clientWidth - 280);
  settings.answersWidth = Math.round(Math.max(MIN_ANSWERS, Math.min(width, MAX_ANSWERS, room)));
  draw();
  if (isDone) save();
}

handle.addEventListener("pointerdown", (event) => {
  event.preventDefault();
  handle.setPointerCapture(event.pointerId);
  const start = event.clientX + settings.answersWidth;
  const move = (e: PointerEvent) => resize(start - e.clientX, false);
  handle.addEventListener("pointermove", move);
  handle.addEventListener("lostpointercapture", () => {
    handle.removeEventListener("pointermove", move);
    save();
  }, { once: true });
});
handle.addEventListener("keydown", (event) => {
  const step = { ArrowLeft: 10, ArrowRight: -10 }[event.key];
  if (step) resize(settings.answersWidth + step, true);
});
notebook.append(handle, totalBar);

window.addEventListener("keydown", (event) => {
  if (!(isMac ? event.metaKey : event.ctrlKey) || event.altKey || event.shiftKey) return;
  if (document.querySelector("dialog")) return;
  const shortcut = { n: () => newSheet(folder), ",": () => openSettings(settings, apply), "\\": toggleSidebar }[event.key];
  if (!shortcut) return;
  event.preventDefault();
  shortcut();
});
// The web view's own menu offers to reload the page.
window.addEventListener("contextmenu", (event) => {
  if (backend.inApp && !(event.target as Element).closest(".cm-content, input")) event.preventDefault();
});
prefersDark.addEventListener("change", draw);
window.addEventListener("focus", () => void answer());

setLanguage(settings.language);
draw();
if (library.sheets.length === 0) {
  newSheet(null);
} else {
  const last = library.sheets.find((sheet) => sheet.id === library.selected) ?? newest(library.sheets);
  folder = last.folder;
  select(last.id);
}
if (issue?.kind === "recovered") {
  showMessage(t("recoveredTitle"), t("recoveredMessage").replace("{file}", issue.backup));
} else if (issue) {
  showMessage(t("unreadableTitle"), t("unreadableMessage"));
}
backend.keepRatesFresh(ratesFetchedAt, () => void answer());
