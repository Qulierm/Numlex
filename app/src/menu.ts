import { dot, el, icon } from "./dom.ts";

export interface Item {
  title: string;
  run?: () => void;
  isDestructive?: boolean;
  /** Set on items of which one is chosen. */
  isChecked?: boolean;
  /** Shown at the end of the item. */
  detail?: string;
  /** Shown as a dot before the title. */
  color?: string;
  /** Shown under a title of their own. */
  items?: Item[];
}

let close: (() => void) | undefined;

/**
 * A context menu at the pointer, or under `event`'s target from the keyboard.
 * With an `anchor` it belongs to that button and opens under it.
 */
export function openMenu(event: MouseEvent, items: Item[], anchor?: HTMLElement) {
  event.preventDefault();
  close?.();
  const before = document.activeElement as HTMLElement | null;
  const button = (item: Item) =>
    el("button", {
      role: item.isChecked === undefined ? "menuitem" : "menuitemradio",
      "aria-checked": item.isChecked === undefined ? undefined : String(item.isChecked),
      class: item.isDestructive ? "destructive" : undefined,
      onclick: () => {
        close?.();
        item.run?.();
      },
    },
      item.isChecked !== undefined && icon("check"),
      item.color && dot(item.color),
      el("span", {}, item.title),
      item.detail && el("small", {}, item.detail));
  const menu = el("div", { class: "menu", role: "menu" });
  for (const item of items) {
    if (item.items) {
      const group = el("div", { role: "group", "aria-label": item.title });
      group.append(el("div", { class: "menu-title" }, item.title), ...item.items.map(button));
      menu.append(group);
    } else {
      menu.append(button(item));
    }
  }
  const outside = (e: Event) => {
    if (!menu.contains(e.target as Node)) close?.();
  };
  let typed = "";
  let typedAt = 0;
  const keys = (e: KeyboardEvent) => {
    const buttons = [...menu.querySelectorAll("button")];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    const isLetter = e.key.length === 1 && e.key !== " " && !e.metaKey && !e.ctrlKey && !e.altKey;
    if (isLetter) {
      typed = e.timeStamp - typedAt < 800 ? typed + e.key : e.key;
      typedAt = e.timeStamp;
      buttons.find((b) => b.innerText.trim().toLowerCase().startsWith(typed.toLowerCase()))?.focus();
    } else if (step) buttons.at((at + step) % buttons.length)?.focus();
    else if (e.key === "Escape" || e.key === "Tab") close?.();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  close = () => {
    close = undefined;
    document.removeEventListener("pointerdown", outside, true);
    window.removeEventListener("blur", blurred);
    menu.remove();
    before?.focus();
  };
  const blurred = () => close?.();
  menu.addEventListener("keydown", keys);
  document.addEventListener("pointerdown", outside, true);
  window.addEventListener("blur", blurred);
  // A modal dialog covers everything outside it.
  (document.querySelector("dialog[open]") ?? document.body).append(menu);

  const target = (anchor ?? (event.target as HTMLElement)).getBoundingClientRect();
  const isPointer = !anchor && (event.clientX > 0 || event.clientY > 0);
  if (anchor) menu.style.minWidth = `${target.width}px`;
  const x = isPointer ? event.clientX : anchor ? target.right - menu.offsetWidth : target.left + 12;
  const isAbove = anchor && target.bottom + menu.offsetHeight + 12 > innerHeight && target.top > menu.offsetHeight + 12;
  const y = isPointer ? event.clientY : isAbove ? target.top - menu.offsetHeight - 6 : target.bottom + (anchor ? 6 : 0);
  menu.style.left = `${Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8))}px`;
  menu.style.top = `${Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8))}px`;
  const first = menu.querySelector<HTMLElement>("[aria-checked=true]") ?? menu.querySelector("button");
  first?.scrollIntoView({ block: "center" });
  first?.focus();
}
