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
  list: '<path d="M6.5 5h8M6.5 9h8M6.5 13h8M3.5 5h.01M3.5 9h.01M3.5 13h.01"/>',
  folder: '<path d="M2.5 5.5A1.5 1.5 0 0 1 4 4h2.6l1.8 1.8H14a1.5 1.5 0 0 1 1.5 1.5v5.2A1.5 1.5 0 0 1 14 14H4a1.5 1.5 0 0 1-1.5-1.5z"/>',
  light: '<circle cx="9" cy="9" r="3"/><path d="M9 2.5v1.2M9 14.3v1.2M2.5 9h1.2M14.3 9h1.2M4.4 4.4l.9.9M12.7 12.7l.9.9M4.4 13.6l.9-.9M12.7 5.3l.9-.9"/>',
  dark: '<path d="M14.5 10.6A6 6 0 0 1 7.4 3.5a6 6 0 1 0 7.1 7.1z"/>',
  auto: '<circle cx="9" cy="9" r="6"/><path d="M9 3a6 6 0 0 1 0 12z" fill="currentColor"/>',
};

export function icon(name: keyof typeof paths): HTMLElement {
  const holder = el("span", { class: "icon", "aria-hidden": "true" });
  holder.innerHTML = `<svg viewBox="0 0 18 18">${paths[name]}</svg>`;
  return holder;
}

export const isMac = navigator.userAgent.includes("Mac");
export const shortcut = (key: string) => (isMac ? `⌘${key}` : `Ctrl+${key}`);
