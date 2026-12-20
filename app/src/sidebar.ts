import type { Folder, Library, Sheet } from "./backend.ts";
import { el, icon, shortcut } from "./dom.ts";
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
  removeFolder(folder: Folder): void;
  toggleSidebar(): void;
  openSettings(): void;
}

export class Sidebar {
  readonly #root: HTMLElement;
  readonly #actions: Actions;
  #library!: Library;
  #folder: string | null = null;
  #sort: Settings["sort"] = "edited";
  /** The sheet or folder whose title is being edited. */
  #renaming: string | null = null;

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
    const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("#sidebar [data-id]");
    const { newSheet, newFolder, openSettings, toggleSidebar } = this.#actions;
    const sheets = this.#library.sheets
      .filter((sheet) => sheet.folder === this.#folder)
      .sort(this.#order());
    const tool = (name: "sidebar" | "settings" | "plus", title: string, run: () => void, key = "") =>
      el("button", { class: "tool", title: key ? `${title} (${shortcut(key)})` : title, "aria-label": title, onclick: run }, icon(name));
    this.#root.replaceChildren(
      el("header", { "data-tauri-drag-region": "" },
        tool("settings", t("settings"), openSettings, ","),
        tool("sidebar", t("hideSheets"), toggleSidebar, "\\"),
      ),
      el("button", { class: "button new-sheet", onclick: () => newSheet(this.#folder) },
        icon("plus"), el("span", {}, t("newSheet")), el("kbd", {}, shortcut("N"))),
      el("nav", { class: "sheets", "aria-label": t("showSheets") },
        ...sheets.map((sheet) => this.#sheet(sheet)),
        sheets.length === 0 && el("p", { class: "empty" }, t("folderEmpty")),
      ),
      el("nav", { class: "folders", "aria-label": t("moveToFolder") },
        this.#tab(null),
        ...this.#library.folders.map((folder) => this.#tab(folder)),
        el("button", { class: "folder new", onclick: newFolder }, icon("plus"), el("span", {}, t("newFolder"))),
      ),
    );
    this.#root.querySelector(".sheets")!.scrollTop = scroll;
    if (focused) this.#root.querySelector<HTMLElement>(`[data-id="${focused.dataset.id}"]`)?.focus();
  }

  #order(): (a: Sheet, b: Sheet) => number {
    if (this.#sort === "created") return (a, b) => b.createdAt - a.createdAt;
    if (this.#sort === "edited") return (a, b) => b.modifiedAt - a.modifiedAt;
    const { compare } = new Intl.Collator(currentLanguage(), { numeric: true });
    return (a, b) => compare(a.title, b.title) || b.createdAt - a.createdAt;
  }

  #sheet(sheet: Sheet): HTMLElement {
    const { select, remove, move } = this.#actions;
    const places: Item[] = [null, ...this.#library.folders]
      .filter((folder) => (folder?.id ?? null) !== sheet.folder)
      .map((folder) => ({
        title: folder?.title ?? t("folderGeneral"),
        run: () => move(sheet, folder?.id ?? null),
      }));
    const menu: Item[] = [{ title: t("rename"), run: () => this.rename(sheet.id) }];
    if (places.length > 0) menu.push({ title: t("moveToFolder"), items: places });
    menu.push({ title: t("deleteSheet"), isDestructive: true, run: () => remove(sheet) });
    if (this.#renaming === sheet.id) {
      return el("div", { class: "sheet" }, this.#field(sheet.title, (title) => this.#actions.rename(sheet, title)));
    }
    return el("button", {
      class: "sheet",
      "data-id": sheet.id,
      "aria-current": sheet.id === this.#library.selected ? "true" : undefined,
      onclick: () => select(sheet.id),
      ondblclick: () => this.rename(sheet.id),
      oncontextmenu: (event: MouseEvent) => openMenu(event, menu),
    },
      el("span", { class: "title" }, sheet.title),
      el("span", { class: "detail" },
        el("time", {}, date(this.#sort === "created" ? sheet.createdAt : sheet.modifiedAt)),
        el("span", {}, lineCount(sheet.content.split("\n").length)),
      ),
    );
  }

  #tab(folder: Folder | null): HTMLElement {
    const { showFolder, newSheet, removeFolder } = this.#actions;
    const id = folder?.id ?? null;
    if (folder && this.#renaming === folder.id) {
      return el("div", { class: "folder" },
        icon("folder"),
        this.#field(folder.title, (title) => this.#actions.renameFolder(folder, title)),
      );
    }
    const menu: Item[] = [{ title: t("newSheetInFolder"), run: () => newSheet(id) }];
    if (folder) {
      menu.push(
        { title: t("renameFolder"), run: () => this.rename(folder.id) },
        { title: t("deleteFolder"), isDestructive: true, run: () => removeFolder(folder) },
      );
    }
    return el("button", {
      class: "folder",
      "data-id": id ?? "general",
      "aria-current": id === this.#folder ? "true" : undefined,
      onclick: () => showFolder(id),
      oncontextmenu: (event: MouseEvent) => openMenu(event, menu),
    }, icon(folder ? "folder" : "list"), el("span", { class: "title" }, folder?.title ?? t("folderGeneral")));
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
