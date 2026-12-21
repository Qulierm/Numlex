import { dot, el, icon, type IconName } from "./dom.ts";

export interface SliderItem {
  value: number;
  min: number;
  max: number;
  caption: string;
  format: (value: number) => string;
  onChange: (value: number) => void;
}

export interface IconChoice {
  name: IconName;
  label: string;
  isChosen: boolean;
  run: () => void;
}

export interface Item {
  title?: string;
  run?: () => void;
  isDestructive?: boolean;
  isDisabled?: boolean;
  /** Set on items of which one is chosen. */
  isChecked?: boolean;
  /** Shown as an icon before the title. */
  icon?: IconName;
  /** Shown at the end of the item. */
  detail?: string;
  /** Shown as a dot before the title. */
  color?: string;
  /** Tooltip text for disabled or explanatory items. */
  tooltip?: string;
  /** Opens as a cascading submenu beside the item. */
  items?: Item[];
  /** Renders a compact grid of selectable icons. */
  iconGrid?: IconChoice[];
  /** Draws a horizontal separator line. */
  isSeparator?: boolean;
  /** Renders an inline discrete slider without closing the menu. */
  slider?: SliderItem;
}

let close: (() => void) | undefined;
let currentAnchor: HTMLElement | undefined;

/**
 * A context menu at the pointer, or under `event`'s target from the keyboard.
 * With an `anchor` it belongs to that button and opens under it.
 */
export function openMenu(event: MouseEvent, items: Item[], anchor?: HTMLElement) {
  event.preventDefault();
  if (anchor && anchor === currentAnchor) {
    close?.();
    return;
  }
  close?.();
  const host = document.querySelector("dialog[open]") ?? document.body;
  const before = document.activeElement as HTMLElement | null;
  const viaKeyboard = event.detail === 0 && !anchor;
  const openMenus: HTMLElement[] = [];

  const dismiss = () => {
    close = undefined;
    currentAnchor = undefined;
    document.removeEventListener("pointerdown", outside, true);
    window.removeEventListener("blur", blurred);
    window.removeEventListener("resize", blurred);
    for (const panel of openMenus) panel.remove();
    if (document.documentElement.classList.contains("using-keyboard")) {
      before?.focus();
    }
  };

  function buildPanel(list: Item[], isSubmenu: boolean, onCloseSelf?: () => void): HTMLElement {
    const menu = el("div", {
      class: isSubmenu ? "menu submenu" : "menu",
      role: "menu",
      tabindex: -1,
    });
    let submenuEl: HTMLElement | null = null;
    let submenuButton: HTMLElement | null = null;
    let submenuTimer: number | undefined;
    let active: HTMLButtonElement | null = null;

    const closeSubmenu = () => {
      window.clearTimeout(submenuTimer);
      submenuTimer = undefined;
      if (submenuEl) {
        const index = openMenus.indexOf(submenuEl);
        if (index >= 0) openMenus.splice(index, 1);
        submenuEl.remove();
        submenuEl = null;
      }
      if (submenuButton) {
        submenuButton.classList.remove("submenu-open");
        submenuButton = null;
      }
    };

    const setActive = (button: HTMLButtonElement | null) => {
      if (active === button) return;
      active?.removeAttribute("data-active");
      active = button;
      active?.setAttribute("data-active", "");
    };

    const openSubmenu = (item: Item, button: HTMLButtonElement) => {
      if (submenuButton === button && submenuEl) return;
      closeSubmenu();
      const child = buildPanel(item.items!, true, () => {
        closeSubmenu();
        menu.focus({ preventScroll: true });
      });
      openMenus.push(child);
      host.append(child);
      const rect = button.getBoundingClientRect();
      const rightSpace = innerWidth - rect.right - 8;
      const fitsRight = rightSpace >= child.offsetWidth;
      const x = fitsRight ? rect.right - 2 : Math.max(8, rect.left - child.offsetWidth + 2);
      const y = Math.max(8, Math.min(rect.top - 4, innerHeight - child.offsetHeight - 8));
      child.style.left = `${Math.max(8, Math.min(x, innerWidth - child.offsetWidth - 8))}px`;
      child.style.top = `${y}px`;
      submenuEl = child;
      submenuButton = button;
      button.classList.add("submenu-open");
    };

    const hasCheck = list.some((item) => item.isChecked !== undefined);

    for (const item of list) {
      if (item.iconGrid) {
        const grid = el("div", { class: "menu-icon-grid", role: "group" },
          ...item.iconGrid.map((choice) => el("button", {
            class: choice.isChosen ? "menu-icon-cell chosen" : "menu-icon-cell",
            role: "menuitemradio",
            "aria-checked": String(choice.isChosen),
            "aria-label": choice.label,
            title: choice.label,
            tabindex: -1,
            onclick: (e: MouseEvent) => {
              e.stopPropagation();
              close?.();
              choice.run();
            },
          }, icon(choice.name))));
        menu.append(grid);
        continue;
      }
      if (item.isSeparator) {
        menu.append(el("div", { class: "menu-separator", role: "separator" }));
        continue;
      }
      if (item.slider) {
        const { value, min, max, caption, format, onChange } = item.slider;
        const readout = el("output", { class: "menu-slider-value" }, format(value));
        const input = el("input", {
          type: "range",
          class: "menu-slider-input",
          min,
          max,
          step: 1,
          "aria-label": caption,
        });
        input.value = String(value);
        input.addEventListener("input", () => {
          const next = Number(input.value);
          readout.textContent = format(next);
          onChange(next);
        });
        input.addEventListener("pointerdown", (e) => e.stopPropagation());
        const ticks = el("div", { class: "menu-slider-ticks", "aria-hidden": "true" },
          ...Array.from({ length: max - min + 1 }, () => el("span")));
        const track = el("div", { class: "menu-slider-track" }, input, ticks);
        menu.append(
          el("div", {
            class: "menu-slider",
            onpointerenter: () => {
              setActive(null);
              closeSubmenu();
            },
          },
            el("div", { class: "menu-slider-row" }, track, readout),
            el("div", { class: "menu-slider-caption" }, caption),
          ),
        );
        continue;
      }
      const hasSubmenu = Boolean(item.items && item.items.length > 0);
      const button = el("button", {
        role: item.isChecked === undefined ? "menuitem" : "menuitemradio",
        "aria-checked": item.isChecked === undefined ? undefined : String(item.isChecked),
        "aria-haspopup": hasSubmenu ? "menu" : undefined,
        disabled: item.isDisabled ? true : undefined,
        title: item.tooltip,
        tabindex: -1,
        class: [
          item.isDestructive ? "destructive" : "",
          item.isDisabled ? "disabled" : "",
        ].filter(Boolean).join(" ") || undefined,
        onpointerenter: () => {
          if (item.isDisabled) {
            setActive(null);
            window.clearTimeout(submenuTimer);
            submenuTimer = window.setTimeout(closeSubmenu, 120);
            return;
          }
          setActive(button);
          window.clearTimeout(submenuTimer);
          if (hasSubmenu) {
            submenuTimer = window.setTimeout(() => openSubmenu(item, button), 90);
          } else {
            submenuTimer = window.setTimeout(closeSubmenu, 120);
          }
        },
        onpointerleave: () => {
          if (submenuButton !== button) setActive(null);
        },
        onclick: (e: MouseEvent) => {
          e.stopPropagation();
          if (item.isDisabled) return;
          if (hasSubmenu) {
            openSubmenu(item, button);
            return;
          }
          close?.();
          item.run?.();
        },
      },
        hasCheck && icon("check"),
        item.icon && icon(item.icon),
        item.color && dot(item.color),
        el("span", { class: "menu-label" }, item.title ?? ""),
        item.detail && el("small", {}, item.detail),
        hasSubmenu && el("span", { class: "menu-arrow", "aria-hidden": "true" }, icon("chevronRight")),
      );
      if (hasCheck && item.isChecked === undefined) {
        button.querySelector(".icon")?.setAttribute("style", "visibility:hidden");
      }
      menu.append(button);
    }

    const enabledButtons = () => [...menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    let typed = "";
    let typedAt = 0;

    menu.addEventListener("keydown", (e: KeyboardEvent) => {
      if (submenuEl && e.key !== "ArrowLeft" && e.key !== "Escape") {
        return;
      }
      const buttons = enabledButtons();
      if (buttons.length === 0) return;
      const at = active ? buttons.indexOf(active) : -1;
      const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      const isLetter = e.key.length === 1 && e.key !== " " && !e.metaKey && !e.ctrlKey && !e.altKey;
      if (isLetter) {
        typed = e.timeStamp - typedAt < 800 ? typed + e.key : e.key;
        typedAt = e.timeStamp;
        const match = buttons.find((b) => b.innerText.trim().toLowerCase().startsWith(typed.toLowerCase()));
        if (match) {
          setActive(match);
          match.scrollIntoView({ block: "nearest" });
        }
      } else if (step) {
        const nextIndex = at < 0 ? (step > 0 ? 0 : buttons.length - 1) : (at + step + buttons.length) % buttons.length;
        const next = buttons[nextIndex]!;
        setActive(next);
        next.scrollIntoView({ block: "nearest" });
      } else if (e.key === "ArrowRight" && active) {
        const index = [...menu.querySelectorAll<HTMLButtonElement>("button")].indexOf(active);
        const item = list.filter((entry) => !entry.isSeparator && !entry.slider)[index];
        if (item?.items?.length) {
          openSubmenu(item, active);
          submenuEl?.focus();
        }
      } else if (e.key === "ArrowLeft" && isSubmenu) {
        onCloseSelf?.();
      } else if (e.key === "Enter" || e.key === " ") {
        if (active) active.click();
      } else if (e.key === "Escape" || e.key === "Tab") {
        close?.();
      } else {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    });

    if (!isSubmenu) {
      menu.addEventListener("pointerleave", () => {
        if (!submenuEl) setActive(null);
      });
    }

    menu.dataset.hasCheck = String(hasCheck);
    return menu;
  }

  const outside = (e: Event) => {
    const target = e.target as Node;
    if (currentAnchor?.contains(target)) return;
    if (!openMenus.some((panel) => panel.contains(target))) close?.();
  };
  const blurred = () => close?.();

  const rootMenu = buildPanel(items, false);
  openMenus.push(rootMenu);
  close = dismiss;
  currentAnchor = anchor;
  document.addEventListener("pointerdown", outside, true);
  window.addEventListener("blur", blurred);
  window.addEventListener("resize", blurred);
  host.append(rootMenu);

  const target = (anchor ?? (event.target as HTMLElement)).getBoundingClientRect();
  const isPointer = !anchor && (event.clientX > 0 || event.clientY > 0);
  if (anchor) rootMenu.style.minWidth = `${target.width}px`;
  const x = isPointer ? event.clientX : anchor ? target.right - rootMenu.offsetWidth : target.left + 12;
  const isAbove = anchor && target.bottom + rootMenu.offsetHeight + 12 > innerHeight && target.top > rootMenu.offsetHeight + 12;
  const y = isPointer ? event.clientY : isAbove ? target.top - rootMenu.offsetHeight - 6 : target.bottom + (anchor ? 6 : 0);
  rootMenu.style.left = `${Math.max(8, Math.min(x, innerWidth - rootMenu.offsetWidth - 8))}px`;
  rootMenu.style.top = `${Math.max(8, Math.min(y, innerHeight - rootMenu.offsetHeight - 8))}px`;
  rootMenu.focus({ preventScroll: true });

  if (viaKeyboard || anchor) {
    const first = rootMenu.querySelector<HTMLButtonElement>("[aria-checked=true]:not(:disabled)")
      ?? rootMenu.querySelector<HTMLButtonElement>("button:not(:disabled)");
    if (first) {
      first.setAttribute("data-active", "");
      first.scrollIntoView({ block: "center" });
    }
  }
}
