import { el } from "./dom.ts";

export interface Item {
  title: string;
  run?: () => void;
  isDestructive?: boolean;
  /** Shown under a title of their own. */
  items?: Item[];
}

let close: (() => void) | undefined;

/** A context menu at the pointer, or under `event`'s target from the keyboard. */
export function openMenu(event: MouseEvent, items: Item[]) {
  event.preventDefault();
  close?.();
  const before = document.activeElement as HTMLElement | null;
  const button = (item: Item) =>
    el("button", {
      role: "menuitem",
      class: item.isDestructive ? "destructive" : undefined,
      onclick: () => {
        close?.();
        item.run?.();
      },
    }, item.title);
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
  const keys = (e: KeyboardEvent) => {
    const buttons = [...menu.querySelectorAll("button")];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) buttons.at((at + step) % buttons.length)?.focus();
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
  document.body.append(menu);

  const target = (event.target as HTMLElement).getBoundingClientRect();
  const isPointer = event.clientX > 0 || event.clientY > 0;
  const x = isPointer ? event.clientX : target.left + 12;
  const y = isPointer ? event.clientY : target.bottom;
  menu.style.left = `${Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8))}px`;
  menu.style.top = `${Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8))}px`;
  menu.querySelector("button")?.focus();
}
