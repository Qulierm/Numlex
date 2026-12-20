type Child = Node | string | false | null | undefined;

/** Creates an element; keys that start with `on` add event listeners. */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  properties: Record<string, unknown> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(properties)) {
    if (key.startsWith("on")) {
      element.addEventListener(key.slice(2), value as EventListener);
    } else if (value !== undefined && value !== null && value !== false) {
      element.setAttribute(key, value === true ? "" : String(value));
    }
  }
  element.append(...children.filter((child): child is Node | string => Boolean(child)));
  return element;
}

const paths = {
  sidebar: '<rect x="2.5" y="3.5" width="13" height="11" rx="2.5"/><path d="M7 3.5v11"/>',
  plus: '<path d="M9 4v10M4 9h10"/>',
  minus: '<path d="M4 9h10"/>',
  close: '<path d="M5 5l8 8M13 5l-8 8"/>',
  settings: '<path d="M2.5 5.5h6.5M13 5.5h2.5M2.5 12.5H5M9 12.5h6.5"/><circle cx="11" cy="5.5" r="2"/><circle cx="7" cy="12.5" r="2"/>',
  chevron: '<path d="M6 7.5l3 3 3-3"/>',
  check: '<path d="M4.5 9.5l3 3 6-7"/>',
  list: '<path d="M6.5 5h8M6.5 9h8M6.5 13h8M3.5 5h.01M3.5 9h.01M3.5 13h.01"/>',
  folder: '<path d="M2.5 5.5A1.5 1.5 0 0 1 4 4h2.6l1.8 1.8H14a1.5 1.5 0 0 1 1.5 1.5v5.2A1.5 1.5 0 0 1 14 14H4a1.5 1.5 0 0 1-1.5-1.5z"/>',
};

export type IconName = keyof typeof paths;

export function icon(name: IconName): HTMLElement {
  const holder = el("span", { class: "icon", "aria-hidden": "true" });
  holder.innerHTML = `<svg viewBox="0 0 18 18">${paths[name]}</svg>`;
  return holder;
}

export const dot = (color: string) => el("span", { class: "dot", style: `--color: ${color}`, "aria-hidden": "true" });

export const isMac = navigator.userAgent.includes("Mac");
export const shortcut = (key: string) => (isMac ? `⌘${key}` : `Ctrl+${key}`);
