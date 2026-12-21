import * as backend from "./backend.ts";
import type { Folder, Library, Sheet } from "./backend.ts";
import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { exportSheet, suggestedFilename } from "./sheetfile.ts";
import { el, folderIcons, icon, isFolderIcon, isMac, shortcut } from "./dom.ts";
import { animate } from "./motion.ts";
import { type Item, openMenu } from "./menu.ts";
import type { Settings } from "./settings.ts";
import { currentLanguage, lineCount, t } from "./strings.ts";

export interface Actions {
  newSheet(folder: string | null): void;
  select(sheet: string): void;
  rename(sheet: Sheet, title: string): void;
  move(sheet: Sheet, folder: string | null): void;
  remove(sheet: Sheet): void;
  showFolder(folder: string | null): void;
  newFolder(): void;
  renameFolder(folder: Folder, title: string): void;
  setFolderIcon(folder: Folder, icon: string | null): void;
  removeFolder(folder: Folder): void;
  toggleSidebar(): void;
  openSettings(): void;
  openAppMenu?(event: MouseEvent, anchor: HTMLElement): void;
}

/** The sheets in the list and where they stand, by ID. */
type Rows = Map<string, { row: HTMLElement; box: DOMRect }>;

export class Sidebar {
  readonly #root: HTMLElement;
  readonly #actions: Actions;
  #library!: Library;
  #folder: string | null = null;
  #sort: Settings["sort"] = "edited";
  /** The sheet or folder whose title is being edited. */
  #renaming: string | null = null;
  /** The sheet being dragged inside the window, in a browser. */
  #dragging: string | null = null;
  /** Rows still animating out, kept across redraws so rapid refreshes do not cut them off. */
  #leaving = new Set<HTMLElement>();
  #suppressClick = false;
  #dropTargets = new WeakMap<HTMLElement, () => void>();

  constructor(root: HTMLElement, actions: Actions) {
    this.#root = root;
    this.#actions = actions;
  }

  show(library: Library, folder: string | null, sort: Settings["sort"]) {
    this.#library = library;
    this.#sort = sort;
    this.#folder = folder;
    this.#draw();
  }

  rename(id: string) {
    this.#renaming = id;
    this.#draw();
    const field = this.#root.querySelector<HTMLInputElement>("input.rename");
    field?.focus();
    field?.select();
  }

  #draw() {
    // Typing in the editor refreshes titles; a name being edited stays.
    if (this.#renaming && this.#root.querySelector("input.rename")) return;
    const scroll = this.#root.querySelector(".sheets")?.scrollTop ?? 0;
    const before = this.#rows();
    const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("#sidebar [data-id]");
    const { newSheet, newFolder, openSettings, toggleSidebar, openAppMenu } = this.#actions;
    const sheets = this.#library.sheets
      .filter((sheet) => sheet.folder === this.#folder)
      .sort(this.#order());
    const tool = (name: "sidebar" | "settings" | "plus" | "menu", title: string, run: (event: MouseEvent, anchor: HTMLElement) => void, key = "") =>
      el("button", {
        class: "tool",
        title: key ? `${title} (${shortcut(key)})` : title,
        "aria-label": title,
        onclick: (event: MouseEvent) => run(event, event.currentTarget as HTMLElement),
      }, icon(name));
    const appMenuButton = !isMac && openAppMenu
      ? el("button", {
        class: "tool app-menu-trigger",
        "aria-haspopup": "menu",
        "aria-label": "Numlex",
        title: "Numlex",
        onclick: (event: MouseEvent) => openAppMenu(event, event.currentTarget as HTMLElement),
      }, icon("menu"), el("span", {}, "Numlex"))
      : false;
    this.#root.replaceChildren(
      el("header", { "data-tauri-drag-region": "" },
        appMenuButton,
        el("div", { class: "header-tools" },
          tool("settings", t("settings"), () => openSettings(), ","),
          tool("sidebar", t("hideSheets"), () => toggleSidebar(), "\\"),
        ),
      ),
      el("button", { class: "button new-sheet", title: shortcut("N"), onclick: () => newSheet(this.#folder) },
        icon("plusCapsule"), el("span", {}, t("newSheet"))),
      el("hr"),
      el("nav", { class: "sheets", "aria-label": t("showSheets") },
        ...sheets.map((sheet) => this.#sheet(sheet)),
        sheets.length === 0 && el("p", { class: "empty" }, t("folderEmpty")),
      ),
      el("hr"),
      el("nav", { class: "folders", "aria-label": t("moveToFolder") },
        this.#tab(null),
        ...this.#library.folders.map((folder) => this.#tab(folder)),
        el("button", { class: "folder new", onclick: newFolder }, icon("plus"), el("span", {}, t("newFolder"))),
      ),
    );
    this.#root.querySelector(".sheets")!.scrollTop = scroll;
    const list = this.#root.querySelector<HTMLElement>(".sheets")!;
    for (const row of this.#leaving) list.append(row);
    if (before.size > 0) this.#move(before);
    if (focused && document.documentElement.classList.contains("using-keyboard")) {
      this.#root.querySelector<HTMLElement>(`[data-id="${focused.dataset.id}"]`)?.focus();
    }
  }

  #rows(): Rows {
    const rows = [...this.#root.querySelectorAll<HTMLElement>(".sheets [data-id]")];
    return new Map(rows.map((row) => [row.dataset.id!, { row, box: row.getBoundingClientRect() }]));
  }

  /** Rows glide to their new places, new ones drop in and old ones fade. */
  #move(before: Rows) {
    const list = this.#root.querySelector<HTMLElement>(".sheets")!;
    const after = this.#rows();
    for (const [id, { row, box }] of after) {
      const old = before.get(id)?.box;
      if (!old) animate(row, [{ opacity: 0, transform: "translateY(-16px)" }, { opacity: 1, transform: "none" }], 340);
      else if (Math.abs(old.top - box.top) > 1) {
        animate(row, [{ transform: `translateY(${old.top - box.top}px)` }, { transform: "none" }], 340);
      }
    }
    const { top } = list.getBoundingClientRect();
    for (const [id, { row, box }] of before) {
      if (after.has(id) || this.#renaming === id) continue;
      row.removeAttribute("data-id");
      row.classList.add("leaving");
      row.style.top = `${box.top - top + list.scrollTop}px`;
      row.style.height = `${box.height}px`;
      row.inert = true;
      this.#leaving.add(row);
      list.append(row);
      const leaving = row.animate(
        [
          { opacity: 1, transform: "translateX(0)" },
          { opacity: 0, transform: "translateX(-12px)" },
        ],
        { duration: 280, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)", fill: "forwards" },
      );
      if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
        leaving.cancel();
        this.#leaving.delete(row);
        row.remove();
      } else {
        const done = () => {
          this.#leaving.delete(row);
          row.remove();
        };
        leaving.onfinish = done;
        leaving.oncancel = done;
      }
    }
  }

  #order(): (a: Sheet, b: Sheet) => number {
    if (this.#sort === "created") return (a, b) => b.createdAt - a.createdAt;
    if (this.#sort === "edited") return (a, b) => b.modifiedAt - a.modifiedAt;
    const { compare } = new Intl.Collator(currentLanguage(), { numeric: true });
    return (a, b) => compare(a.title, b.title) || b.createdAt - a.createdAt;
  }

  #armNativeDrag(sheet: Sheet, down: PointerEvent) {
    if (down.button !== 0 || down.ctrlKey || down.metaKey) return;
    this.#suppressClick = false;
    const startX = down.clientX;
    const startY = down.clientY;
    let started = false;
    let released = false;
    let readyPath: string | null = null;
    const pendingPath = backend.prepareDragFile(suggestedFilename(sheet.title), exportSheet(sheet))
      .then((path) => {
        if (released && !started) {
          void backend.removeDragFile(path).catch(() => {});
          return null;
        }
        readyPath = path;
        return path;
      })
      .catch((error) => {
        console.error("The sheet file could not be prepared:", error);
        return null;
      });

    const begin = (path: string) => {
      this.#suppressClick = true;
      let cleaned = false;
      const cleanup = (position?: { x: number; y: number }) => {
        if (cleaned) return;
        cleaned = true;
        if (position) this.#dropAtCursor(sheet, position);
        setTimeout(() => { this.#suppressClick = false; }, 0);
        setTimeout(() => void backend.removeDragFile(path).catch(() => {}), 120_000);
      };
      void startDrag(
        { item: [path], icon: dragIcon(), mode: "copy" },
        (payload) => cleanup(payload.cursorPos as { x: number; y: number }),
      ).catch((error) => {
        console.error("The sheet could not be dragged:", error);
        cleanup();
      });
    };

    const onMove = (event: PointerEvent) => {
      if (started || released) return;
      if ((event.buttons & 1) === 0) {
        stop();
        return;
      }
      if (Math.hypot(event.clientX - startX, event.clientY - startY) < 5) return;
      started = true;
      stop();
      if (readyPath) begin(readyPath);
      else void pendingPath.then((path) => { if (path) begin(path); });
    };

    const onUp = () => {
      released = true;
      stop();
    };

    const stop = () => {
      window.removeEventListener("pointermove", onMove, true);
      window.removeEventListener("pointerup", onUp, true);
      window.removeEventListener("pointercancel", onUp, true);
      if (released && readyPath && !started) {
        void backend.removeDragFile(readyPath).catch(() => {});
        readyPath = null;
      }
    };

    window.addEventListener("pointermove", onMove, true);
    window.addEventListener("pointerup", onUp, true);
    window.addEventListener("pointercancel", onUp, true);
  }

  #dropAtCursor(sheet: Sheet, position: { x: number; y: number }) {
    const scale = isMac ? 1 : (window.devicePixelRatio || 1);
    const x = position.x / scale;
    const y = position.y / scale;
    for (const tab of this.#root.querySelectorAll<HTMLElement>(".folders .folder")) {
      const box = tab.getBoundingClientRect();
      const left = window.screenX + box.left;
      const top = window.screenY + box.top;
      if (x < left || x > left + box.width || y < top || y > top + box.height) continue;
      const id = tab.dataset.id === "general" ? null : tab.dataset.id ?? null;
      if (id !== sheet.folder) {
        const target = id === null ? null : this.#library.folders.find((folder) => folder.id === id)?.id ?? null;
        this.#actions.move(sheet, target);
      }
      return;
    }
  }

  #sheet(sheet: Sheet): HTMLElement {
    const { select, remove, move } = this.#actions;
    const places: Item[] = [null, ...this.#library.folders]
      .filter((folder) => (folder?.id ?? null) !== sheet.folder)
      .map((folder) => ({
        title: folder?.title ?? t("folderGeneral"),
        run: () => move(sheet, folder?.id ?? null),
      }));
    const menu: Item[] = [{ title: t("rename"), icon: "pencil", run: () => this.rename(sheet.id) }];
    if (places.length > 0) menu.push({ title: t("moveToFolder"), items: places });
    menu.push({ title: t("deleteSheet"), icon: "trash", isDestructive: true, run: () => remove(sheet) });
    if (this.#renaming === sheet.id) {
      return el("div", { class: "sheet" }, this.#field(sheet.title, (title) => this.#actions.rename(sheet, title)));
    }
    const row = el("button", {
      class: "sheet",
      "data-id": sheet.id,
      "aria-current": sheet.id === this.#library.selected ? "true" : undefined,
      draggable: !backend.inApp,
      onclick: () => {
        if (this.#suppressClick) {
          this.#suppressClick = false;
          return;
        }
        select(sheet.id);
      },
      ondblclick: () => this.rename(sheet.id),
      oncontextmenu: (event: MouseEvent) => openMenu(event, menu),
      onpointerdown: (event: PointerEvent) => {
        if (backend.inApp) this.#armNativeDrag(sheet, event);
      },
      ondragstart: (event: DragEvent) => {
        if (backend.inApp) {
          event.preventDefault();
          return;
        }
        this.#dragging = sheet.id;
        event.dataTransfer?.setData("application/x-numlex-sheet", sheet.id);
        if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
      },
      ondragend: () => {
        this.#dragging = null;
      },
    },
      el("span", { class: "title" }, sheet.title),
      el("span", { class: "detail" },
        el("time", {}, date(this.#sort === "created" ? sheet.createdAt : sheet.modifiedAt)),
        el("span", {}, lineCount(sheet.content.split("\n").length)),
      ),
    );
    return row;
  }

  #tab(folder: Folder | null): HTMLElement {
    const { showFolder, newSheet, removeFolder } = this.#actions;
    const id = folder?.id ?? null;
    if (folder && this.#renaming === folder.id) {
      return el("div", { class: "folder" },
        icon(isFolderIcon(folder.icon) ? folder.icon : "folder"),
        this.#field(folder.title, (title) => this.#actions.renameFolder(folder, title)),
      );
    }
    const menu: Item[] = [{ title: t("newSheetInFolder"), icon: "plus", run: () => newSheet(id) }];
    if (folder) {
      const currentIcon = isFolderIcon(folder.icon) ? folder.icon : "folder";
      menu.push(
        {
          title: t("folderIcon"),
          icon: currentIcon,
          items: [
            {
              iconGrid: folderIcons.map((name) => ({
                name,
                label: name,
                isChosen: currentIcon === name,
                run: () => this.#actions.setFolderIcon(folder, name === "folder" ? null : name),
              })),
            },
          ],
        },
        { title: t("renameFolder"), icon: "pencil", run: () => this.rename(folder.id) },
        { title: t("deleteFolder"), icon: "trash", isDestructive: true, run: () => removeFolder(folder) },
      );
    }
    const tab = el("button", {
      class: "folder",
      "data-id": id ?? "general",
      "aria-current": id === this.#folder ? "true" : undefined,
      onclick: () => showFolder(id),
      oncontextmenu: (event: MouseEvent) => openMenu(event, menu),
      ondragover: (event: DragEvent) => {
        if (!this.#dragging) return;
        event.preventDefault();
        if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
      },
      ondragenter: (event: DragEvent) => {
        if (!this.#dragging) return;
        event.preventDefault();
        tab.classList.add("drop-target");
      },
      ondragleave: () => tab.classList.remove("drop-target"),
      ondrop: (event: DragEvent) => {
        event.preventDefault();
        tab.classList.remove("drop-target");
        const dragged = this.#dragging ?? event.dataTransfer?.getData("application/x-numlex-sheet");
        const sheet = this.#library.sheets.find((candidate) => candidate.id === dragged);
        if (sheet && sheet.folder !== id) this.#actions.move(sheet, id);
        this.#dragging = null;
      },
    }, icon(folder ? (isFolderIcon(folder.icon) ? folder.icon : "folder") : "listRect"), el("span", { class: "title" }, folder?.title ?? t("folderGeneral")));
    this.#dropTargets.set(tab, () => {});
    return tab;
  }

  #field(title: string, rename: (title: string) => void): HTMLElement {
    let isDone = false;
    const finish = (save: boolean) => {
      if (isDone) return;
      isDone = true;
      this.#renaming = null;
      field.remove();
      if (save && field.value.trim() !== title) rename(field.value.trim());
      else this.#draw();
    };
    const field = el("input", {
      class: "rename",
      "aria-label": t("rename"),
      maxlength: 120,
      onblur: () => finish(true),
      onkeydown: (event: KeyboardEvent) => {
        if (event.isComposing || (event.key !== "Enter" && event.key !== "Escape")) return;
        event.preventDefault();
        finish(event.key === "Enter");
      },
    });
    field.value = title;
    return field;
  }
}

/** The time today, the date before. */
function date(milliseconds: number): string {
  const time = new Date(milliseconds);
  const now = new Date();
  const isToday = time.toDateString() === now.toDateString();
  const year = time.getFullYear() === now.getFullYear() ? undefined : "numeric";
  const options: Intl.DateTimeFormatOptions = isToday
    ? { hour: "numeric", minute: "2-digit" }
    : { day: "numeric", month: "short", year };
  return time.toLocaleString(currentLanguage(), options);
}

function dragIcon(): string {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const context = canvas.getContext("2d");
  if (context) {
    context.fillStyle = "#ffffff";
    context.strokeStyle = "rgba(0, 0, 0, 0.25)";
    context.lineWidth = 2;
    context.beginPath();
    context.roundRect(4, 4, 56, 56, 12);
    context.fill();
    context.stroke();
    context.fillStyle = "#111111";
    context.font = "700 28px system-ui, sans-serif";
    context.textAlign = "center";
    context.textBaseline = "middle";
    context.fillText("nL", 32, 33);
  }
  return canvas.toDataURL("image/png");
}
