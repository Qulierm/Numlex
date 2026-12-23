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
  menu: '<path d="M3 5.5h12M3 9h12M3 12.5h12"/>',
  minus: '<path d="M4 9h10"/>',
  close: '<path d="M5 5l8 8M13 5l-8 8"/>',
  settings: '<path d="M2.5 5.5h6.5M13 5.5h2.5M2.5 12.5H5M9 12.5h6.5"/><circle cx="11" cy="5.5" r="2"/><circle cx="7" cy="12.5" r="2"/>',
  chevron: '<path d="M6 7.5l3 3 3-3"/>',
  chevronRight: '<path d="M7.5 5.5l3.5 3.5-3.5 3.5"/>',
  check: '<path d="M4.5 9.5l3 3 6-7"/>',
  list: '<path d="M6.5 5h8M6.5 9h8M6.5 13h8M3.5 5h.01M3.5 9h.01M3.5 13h.01"/>',
  listRect: '<rect x="2.5" y="3.5" width="13" height="11" rx="2.5"/><path d="M5.5 6.5h.01M8 6.5h4.5M5.5 9h.01M8 9h4.5M5.5 11.5h.01M8 11.5h4.5"/>',
  gem: '<path d="M6 3.2h6l3.2 3.9L9 15 2.8 7.1zM2.8 7.1h12.4M6.6 7.1L9 15l2.4-7.9"/>',
  folder: '<path d="M2.5 5.5A1.5 1.5 0 0 1 4 4h2.6l1.8 1.8H14a1.5 1.5 0 0 1 1.5 1.5v5.2A1.5 1.5 0 0 1 14 14H4a1.5 1.5 0 0 1-1.5-1.5z"/>',
  plusCapsule: '<rect x="1" y="2.5" width="16" height="13" rx="6.5"/><path d="M9 6v6M6 9h6"/>',
  arrowRight: '<path d="M3.5 9h11M10.5 5l4 4-4 4"/>',
  pencil: '<path d="M12.3 3.2l2.5 2.5-8.4 8.4-3.2.7.7-3.2zM10.7 4.8l2.5 2.5"/>',
  trash: '<path d="M3.5 5h11M7 5V3.5a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8V5M5 5l.6 9a1.2 1.2 0 0 0 1.2 1.1h4.4a1.2 1.2 0 0 0 1.2-1.1L13 5M7.5 8v4M10.5 8v4"/>',
  gear: '<circle cx="9" cy="9" r="2.1"/><path d="M7.91 4.53L8.13 2.86L9.87 2.86L10.09 4.53L11.39 5.07L12.73 4.05L13.95 5.27L12.93 6.61L13.47 7.91L15.14 8.13L15.14 9.87L13.47 10.09L12.93 11.39L13.95 12.73L12.73 13.95L11.39 12.93L10.09 13.47L9.87 15.14L8.13 15.14L7.91 13.47L6.61 12.93L5.27 13.95L4.05 12.73L5.07 11.39L4.53 10.09L2.86 9.87L2.86 8.13L4.53 7.91L5.07 6.61L4.05 5.27L5.27 4.05L6.61 5.07Z"/>',
  book: '<path d="M4.5 3.5h8.5a1.5 1.5 0 0 1 1.5 1.5v9.5a1 1 0 0 1-1 1H5.5a2 2 0 0 1-2-2v-8.5a1.5 1.5 0 0 1 1-1.5zM3.5 13a1.5 1.5 0 0 1 1.5-1.5h9.5"/>',
  hash: '<path d="M3.5 6.8h11M3.5 11.2h11M7.3 3l-1.6 12M12.3 3l-1.6 12"/>',
  calendar: '<rect x="2.8" y="4.2" width="12.4" height="11" rx="2"/><path d="M6 2.8v2.8M12 2.8v2.8M2.8 7.5h12.4"/>',
  paintbrush: '<path d="M10.5 3l4.5 4.5-6.2 6.2a2.5 2.5 0 0 1-3.5 0l-.8-.8a2.5 2.5 0 0 1 0-3.5zM8.5 5l4.5 4.5M4.5 13.5c-1.2.4-2 1.2-2 2 1.2 0 2.6-.2 3.3-1"/>',
  fn: '<path d="M11.6 3.5c-1.5 0-2.3 1-2.6 2.8L7.9 12c-.3 1.7-1.1 2.5-2.6 2.5M5.5 8h5.3M11.2 10.2l3.3 3.6M14.5 10.2l-3.3 3.6"/>',
  globe: '<circle cx="9" cy="9" r="6.2"/><ellipse cx="9" cy="9" rx="2.7" ry="6.2"/><path d="M3.1 7h11.8M3.1 11h11.8"/>',
  contrast: '<circle cx="9" cy="9" r="6.2"/><path d="M9 2.8a6.2 6.2 0 0 1 0 12.4z" fill="currentColor" stroke="none"/>',
  app: '<rect x="3" y="3" width="12" height="12" rx="3.2"/>',
  menubar: '<rect x="2.5" y="3.5" width="13" height="11" rx="2.2"/><path d="M2.5 6.8h13M5 5.1h2M9 5.1h1"/>',
  history: '<path d="M3.2 9a5.8 5.8 0 1 0 1.7-4.1L3 6.8M3 3.5v3.3h3.3M9 6v3.2l2.1 1.4"/>',
  placement: '<rect x="2.5" y="3.5" width="13" height="11" rx="2.2"/><rect x="6" y="6.8" width="6" height="4.4" rx="1" fill="currentColor" stroke="none"/>',
  keyboard: '<rect x="2.2" y="4.5" width="13.6" height="9" rx="2"/><path d="M5 7.5h.01M7.7 7.5h.01M10.3 7.5h.01M13 7.5h.01M5.5 10.6h7"/>',
  tag: '<path d="M3 9.4V4.2A1.2 1.2 0 0 1 4.2 3h5.2l5.7 5.7a1.2 1.2 0 0 1 0 1.7l-4.7 4.7a1.2 1.2 0 0 1-1.7 0z"/><circle cx="6.2" cy="6.2" r="1" fill="currentColor" stroke="none"/>',
  percent: '<path d="M13.2 4.8l-8.4 8.4"/><circle cx="5.5" cy="5.5" r="1.7"/><circle cx="12.5" cy="12.5" r="1.7"/>',
  launch: '<path d="M14.2 13v-2.8a3.2 3.2 0 0 0-3.2-3.2H4.2M7.2 4L4 7l3.2 3"/>',
  command: '<path d="M6.8 6.8V4.9a1.9 1.9 0 1 0-1.9 1.9h8.2a1.9 1.9 0 1 0-1.9-1.9v8.2a1.9 1.9 0 1 0 1.9-1.9H4.9a1.9 1.9 0 1 0 1.9 1.9z"/>',
  alignLeft: '<path d="M3 5h12M3 9h8.5M3 13h10.5"/>',
  sort: '<path d="M6 3.5v11M3.6 5.9L6 3.5l2.4 2.4M12 14.5v-11M9.6 12.1L12 14.5l2.4-2.4"/>',
  sum: '<path d="M13 4.8V3.5H4.8L9.6 9l-4.8 5.5H13v-1.3"/>',
  totalBottom: '<rect x="2.5" y="3.5" width="13" height="11" rx="2.2"/><rect x="4.8" y="9.8" width="8.4" height="2.6" rx=".9" fill="currentColor" stroke="none"/>',
  link: '<path d="M7.6 10.4a3 3 0 0 0 4.2 0l2.1-2.1a3 3 0 0 0-4.2-4.2l-.9.9M10.4 7.6a3 3 0 0 0-4.2 0l-2.1 2.1a3 3 0 0 0 4.2 4.2l.9-.9"/>',
  abc: '<path d="M3.2 12.5l2.5-7 2.5 7M4 10.4h3.4M10.5 5.5v7M10.5 9.8a2.1 2.1 0 1 1 4.1.6v.1a2.1 2.1 0 1 1-4.1.5"/>',
  listNumber: '<path d="M7.5 5h7.5M7.5 9h7.5M7.5 13h7.5M3 4h1v3.2M3 11.4c0-.6.5-1 1.1-1s1 .4 1 .9c0 .4-.2.7-.6 1L3 13.7h2.3"/>',
  refresh: '<path d="M14.5 7.5a5.6 5.6 0 0 0-9.9-2.2L3.5 6.5M3.5 3.8v2.7h2.7M3.5 10.5a5.6 5.6 0 0 0 9.9 2.2l1.1-1.2M14.5 14.2v-2.7h-2.7"/>',
  reset: '<path d="M3.5 8.8a5.5 5.5 0 1 0 1.6-3.9L3.5 6.5M3.5 3.5v3h3"/>',
  importFile: '<path d="M9 3v7.5M6.2 7.8L9 10.6l2.8-2.8M3.5 11.2v2.5a1.5 1.5 0 0 0 1.5 1.5h8a1.5 1.5 0 0 0 1.5-1.5v-2.5"/>',
  ruler: '<path d="M12.6 2.8l2.6 2.6-9.8 9.8-2.6-2.6zM10.4 5l1.3 1.3M8.4 7l1.3 1.3M6.4 9l1.3 1.3M4.4 11l1.3 1.3"/>',
  chart: '<path d="M3.5 14.5h11M5.5 14.5V9.5M9 14.5V5.5M12.5 14.5V7.5"/>',
  info: '<circle cx="9" cy="9" r="6.2"/><path d="M9 8.2v4M9 5.7h.01"/>',
  code: '<path d="M6.2 6L3 9l3.2 3M11.8 6L15 9l-3.2 3M10.1 4.5l-2.2 9"/>',
  wallet: '<path d="M3 6.2A1.7 1.7 0 0 1 4.7 4.5h8.2a1.5 1.5 0 0 1 1.5 1.5v1M3 6.2v7.1A1.7 1.7 0 0 0 4.7 15h9.1a1.5 1.5 0 0 0 1.5-1.5V8.5A1.5 1.5 0 0 0 13.8 7H4.7A1.7 1.7 0 0 1 3 5.3"/><circle cx="12.2" cy="11" r=".8" fill="currentColor" stroke="none"/>',
  briefcase: '<rect x="2.5" y="5.8" width="13" height="8.7" rx="1.8"/><path d="M6.5 5.8V4.3A1.3 1.3 0 0 1 7.8 3h2.4a1.3 1.3 0 0 1 1.3 1.3v1.5M2.5 9.8h13"/>',
  home: '<path d="M3.2 8.4L9 3.5l5.8 4.9M4.8 7.5V14a1 1 0 0 0 1 1h6.4a1 1 0 0 0 1-1V7.5"/>',
  cart: '<path d="M2.5 3.5h2l1.6 7.5a1.2 1.2 0 0 0 1.2 1h6a1.2 1.2 0 0 0 1.2-.9l1-4.6H5.2"/><circle cx="7.4" cy="14.3" r="1"/><circle cx="12.8" cy="14.3" r="1"/>',
  plane: '<path d="M14.8 3.6c.4.4.3 1.1-.3 1.7l-3.1 3.1 1.3 5.8-1.4 1.1-2.5-4.3-2.5 2.5.4 2-1.1 1-1.3-2.5-2.5-1.3 1-1.1 2 .4 2.5-2.5-4.3-2.5 1.1-1.4 5.8 1.3 3.1-3.1c.6-.6 1.3-.7 1.7-.3z"/>',
  calculator: '<rect x="3.5" y="2.8" width="11" height="12.4" rx="2"/><rect x="5.8" y="5" width="6.4" height="2.4" rx=".6"/><path d="M6.2 10h.01M9 10h.01M11.8 10h.01M6.2 12.6h.01M9 12.6h.01M11.8 12.6h.01"/>',
  star: '<path d="M9 2.8l1.9 3.8 4.2.6-3 3 .7 4.2L9 12.4l-3.8 2 .7-4.2-3-3 4.2-.6z"/>',
  heart: '<path d="M9 14.5s-5.7-3.4-5.7-7.4a3.1 3.1 0 0 1 5.7-1.7 3.1 3.1 0 0 1 5.7 1.7c0 4-5.7 7.4-5.7 7.4z"/>',
  checkCircle: '<circle cx="9" cy="9" r="6.2" fill="currentColor" stroke="none"/><path d="M6.2 9.2l1.9 1.9 3.8-4.1" stroke="var(--editor)" stroke-width="1.6"/>',
  warning: '<path d="M9 2.8L15.4 14a.9.9 0 0 1-.8 1.3H3.4a.9.9 0 0 1-.8-1.3z" fill="currentColor" stroke="none"/><path d="M9 6.8v3.6M9 12.7v.01" stroke="var(--editor)" stroke-width="1.5"/>',
};

export type IconName = keyof typeof paths;

export const folderIcons = [
  "folder",
  "wallet",
  "briefcase",
  "home",
  "cart",
  "plane",
  "calendar",
  "chart",
  "percent",
  "calculator",
  "star",
  "heart",
] as const satisfies readonly IconName[];

export type FolderIconName = (typeof folderIcons)[number];

export const isFolderIcon = (value: unknown): value is FolderIconName =>
  typeof value === "string" && (folderIcons as readonly string[]).includes(value);

export function icon(name: IconName): HTMLElement {
  const holder = el("span", { class: "icon", "aria-hidden": "true" });
  holder.innerHTML = `<svg viewBox="0 0 18 18">${paths[name]}</svg>`;
  return holder;
}

export const dot = (color: string) => el("span", { class: "dot", style: `--color: ${color}`, "aria-hidden": "true" });

export const isMac = navigator.userAgent.includes("Mac");
export const isWindows = navigator.userAgent.includes("Windows");
export const shortcut = (key: string) => (isMac ? `⌘${key}` : `Ctrl+${key}`);
