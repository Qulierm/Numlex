// What the user can change. The dialog for it is in `preferences.ts`.

import type { Environment } from "./backend.ts";

export interface NamedRow {
  name: string;
  value: string;
}

export interface CustomTimeZoneRow {
  id: string;
  name: string;
  identifier: string;
}

export interface ColorPreset {
  id: string;
  name: string;
  surface: Settings["surface"];
  colors: Partial<Record<Role, string>>;
}

export const roles = [
  "numbers", "operators", "variables", "units", "specifiers", "headings", "comments", "labels",
] as const;
export type Role = (typeof roles)[number];

/** The colors of the Swift app; each has a light and a dark version. */
export const presets = ["standardText", "cyan", "green", "pinkPurple", "blue", "moneyPurple"] as const;

const choices = {
  appearance: ["auto", "light", "dark", "black"],
  appIcon: ["dark", "light"],
  launch: ["last", "new"],
  newSheetStart: ["line", "heading"],
  sort: ["edited", "created", "name"],
  commandN: ["sheet", "window"],
  quickPlacement: ["remembered", "centered"],
  statistic: ["sum", "average", "count", "median"],
  region: ["system", "standard", "northAmerica", "westernEurope", "easternEurope"],
  notation: ["automatic", "decimal", "scientific", "engineering", "fraction", "timespan", "custom"],
  negative: ["minus", "parentheses", "trailingMinus"],
  currency: ["before", "beforeSpaced", "after", "afterSpaced"],
  localUnits: ["off", "metric", "us", "uk"],
  fontDesign: ["system", "rounded", "serif", "mono"],
  alignment: ["left", "right"],
  surface: ["neutral", "sand", "slate", "sage", "blush"],
} as const;
type Choices = typeof choices;
export type Choice = keyof Choices;

const numbers = {
  decimalPlaces: [0, 10],
  fontSize: [12, 32],
  fontWeight: [100, 900],
  answersWidth: [140, 400],
  sidebarWidth: [180, 360],
} as const;
export type Amount = keyof typeof numbers;

export const denominators = [8, 16, 32, 64, 1000];

const defaults = {
  language: "auto",
  appearance: "auto",
  appIcon: "dark",
  launch: "last",
  newSheetStart: "line",
  sort: "edited",
  commandN: "sheet",
  sidebar: true,
  sidebarWidth: 200,
  hideSidebarButton: false,
  lineNumbers: true,

  showTotal: true,
  statistic: "sum",
  reserveTotal: true,
  totalLinked: true,
  totalVariables: true,

  padOperators: true,
  replaceAsterisk: true,
  replaceBacktick: false,
  quickOperators: true,
  groupNumbers: true,
  continueAnswer: true,

  region: "system",
  decimalPlaces: 10,
  showThousands: true,
  compact: false,
  notation: "automatic",
  maxDenominator: 16,
  pattern: "#,##0.00",
  negative: "minus",
  currency: "before",
  convertOnPaste: false,
  localUnits: "off",

  fontDesign: "system",
  /** An installed family, or empty for `fontDesign`. */
  fontFamily: "",
  fontWeight: 400,
  fontItalic: false,
  fontSize: 20,
  answersWidth: 200,
  alignment: "left",
  surface: "neutral",
  /** A preset or `#rrggbb` for every role that is not the default. */
  colors: {} as Partial<Record<Role, string>>,
  colorPresets: [] as ColorPreset[],

  constants: [] as NamedRow[],
  units: [] as NamedRow[],
  taxPreset: "",
  taxName: "Sales Tax",
  taxRate: "",
  holidayRegion: "automatic",
  workHours: "8",
  customTimeZones: [] as CustomTimeZoneRow[],

  quickMenuBarIcon: true,
  quickKeepInput: true,
  quickPlacement: "remembered",
  quickShortcut: "Alt+CommandOrControl+N",

  updatesAuto: true,
};

type Widened<K, T> = K extends Choice ? Choices[K][number] : T extends string ? string : T;
export type Settings = { [K in keyof typeof defaults]: Widened<K, (typeof defaults)[K]> };
type KeysOf<T> = { [K in keyof Settings]: Settings[K] extends T ? K : never }[keyof Settings];
export type Switch = KeysOf<boolean>;

export const defaultSettings = defaults as Settings;
export const defaultColors: Record<Role, string> = {
  numbers: "cyan",
  operators: "standardText",
  variables: "green",
  units: "pinkPurple",
  specifiers: "standardText",
  headings: "standardText",
  comments: "blue",
  labels: "standardText",
};

export const limits = (key: Amount) => numbers[key];
export const options = <K extends Choice>(key: K): Choices[K] => choices[key];

export const within = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

const isColor = (value: unknown) =>
  typeof value === "string" && ((presets as readonly string[]).includes(value) || /^#[0-9a-f]{6}$/i.test(value));

function readRows(saved: unknown): NamedRow[] {
  if (!Array.isArray(saved)) return [];
  const text = (value: unknown) => (typeof value === "string" ? value : "");
  return saved
    .map((row) => ({ name: text(row?.name), value: text(row?.value) }))
    .filter((row) => row.name || row.value);
}

/** Saved settings, with the defaults for whatever is missing or unusable. */
export function readSettings(saved: unknown): Settings {
  const stored = (saved && typeof saved === "object" ? saved : {}) as Record<string, unknown>;
  const settings: Record<string, unknown> = { ...defaults };
  for (const [key, value] of Object.entries(defaults)) {
    if (typeof stored[key] === typeof value) settings[key] = stored[key];
  }
  for (const [key, known] of Object.entries(choices)) {
    if (!(known as readonly unknown[]).includes(settings[key])) settings[key] = defaults[key as Choice];
  }
  for (const [key, [low, high]] of Object.entries(numbers)) {
    const value = Math.round(settings[key] as number);
    settings[key] = Number.isFinite(value) ? within(value, low, high) : defaults[key as Amount];
  }
  if (!denominators.includes(settings.maxDenominator as number)) settings.maxDenominator = defaults.maxDenominator;
  const colors = (settings.colors ?? {}) as Record<string, unknown>;
  settings.colors = cleanColors(colors);
  settings.colorPresets = readColorPresets(stored.colorPresets);
  settings.constants = readRows(stored.constants);
  settings.units = readRows(stored.units);
  if (settings.quickPlacement !== "remembered" && settings.quickPlacement !== "centered") {
    settings.quickPlacement = "remembered";
  }
  if (typeof settings.quickShortcut !== "string") settings.quickShortcut = "Alt+CommandOrControl+N";
  const zones = Array.isArray(stored.customTimeZones) ? stored.customTimeZones : [];
  settings.customTimeZones = zones
    .filter((zone): zone is Record<string, unknown> => Boolean(zone) && typeof zone === "object")
    .map((zone) => ({
      id: typeof zone.id === "string" && zone.id ? zone.id : crypto.randomUUID(),
      name: typeof zone.name === "string" ? zone.name : "",
      identifier: typeof zone.identifier === "string" ? zone.identifier : "",
    }))
    .filter((zone) => zone.name !== "" || zone.identifier !== "")
    .slice(0, 100);
  return settings as Settings;
}

const cleanColors = (raw: unknown): Partial<Record<Role, string>> => {
  const colors = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  return Object.fromEntries(
    roles.filter((role) => isColor(colors[role])).map((role) => [role, colors[role]]),
  ) as Partial<Record<Role, string>>;
};

function readColorPresets(saved: unknown): ColorPreset[] {
  if (!Array.isArray(saved)) return [];
  return saved
    .filter((entry): entry is Record<string, unknown> => Boolean(entry) && typeof entry === "object")
    .map((entry) => {
      const name = typeof entry.name === "string" ? entry.name.trim().slice(0, 40) : "";
      const surface = (choices.surface as readonly unknown[]).includes(entry.surface)
        ? (entry.surface as Settings["surface"])
        : "neutral";
      return {
        id: typeof entry.id === "string" && entry.id ? entry.id : crypto.randomUUID(),
        name,
        surface,
        colors: cleanColors(entry.colors),
      };
    })
    .filter((preset) => preset.name !== "")
    .slice(0, 30);
}

export function separator(type: "decimal" | "group"): string {
  const parts = new Intl.NumberFormat(undefined, { useGrouping: true }).formatToParts(1234567.8);
  return parts.find((part) => part.type === type)?.value ?? (type === "decimal" ? "." : ",");
}

/** The settings the engine needs. */
export function environment(settings: Settings): Environment {
  const now = new Date();
  const { notation, pattern, maxDenominator, negative, currency, localUnits } = settings;
  const { padOperators, replaceAsterisk, replaceBacktick, quickOperators, groupNumbers } = settings;
  const decimal = separator("decimal");
  const grouping = separator("group");
  return {
    today: [now.getFullYear(), now.getMonth() + 1, now.getDate()],
    decimalSeparator: decimal,
    groupingSeparator: grouping,
    region: settings.region,
    decimalPlaces: settings.decimalPlaces,
    showThousands: settings.showThousands,
    compact: settings.compact,
    presentation: { notation, pattern, maxDenominator, negative, currency },
    localUnits: localUnits === "off" ? null : localUnits,
    typing: { padOperators, replaceAsterisk, replaceBacktick, quickOperators, groupNumbers },
    total: {
      statistic: settings.statistic,
      includeLinked: settings.totalLinked,
      includeVariables: settings.totalVariables,
    },
    constants: settings.constants,
    units: settings.units.map(({ name, value }) => ({ name, definition: value })),
    tax: {
      preset: settings.taxPreset,
      name: settings.taxName,
      ratePercent: taxRateValue(settings.taxRate, settings.region, decimal, grouping),
    },
    temporal: {
      hoursPerWorkday: workHoursValue(settings.workHours),
      holidayRegion: settings.holidayRegion || "automatic",
      customTimeZones: settings.customTimeZones,
      now: now.getTime() / 1000,
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      utcOffsetSeconds: -now.getTimezoneOffset() * 60,
      localeRegion: settings.region === "system" ? localeRegion() : undefined,
      clockStyle: settings.region === "system" ? clockStyle() : undefined,
    },
  };
}

function workHoursValue(text: string): number {
  const value = Number(text.trim().replace(",", "."));
  return Number.isFinite(value) ? value : 8;
}

function localeRegion(): string | undefined {
  const locale = Intl.DateTimeFormat().resolvedOptions().locale;
  const match = /[-_]([A-Za-z]{2})(?:[-_]|$)/.exec(locale);
  return match?.[1]?.toUpperCase();
}

function clockStyle(): string {
  const cycle = new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hourCycle;
  return cycle === "h23" || cycle === "h24" ? "twentyFourHour" : "twelveHour";
}

/** The tax-rate field text as a finite percent, or null when unset/invalid. */
export function taxRateValue(text: string, region: string, decimal: string, grouping: string): number | null {
  let value = text.trim().replaceAll("%", "").trim();
  if (!value) return null;
  const decimalComma = region === "westernEurope" || region === "easternEurope"
    || (region === "system" && decimal === ",");
  if (grouping) value = value.split(grouping).join("");
  if (decimalComma) value = value.replace(",", ".");
  else value = value.replaceAll(",", "");
  if (!/^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(value)) return null;
  const number = Number(value);
  return Number.isFinite(number) && number >= 0 && number < 100 ? number : null;
}

const designs: Record<Settings["fontDesign"], string> = {
  system: '-apple-system, BlinkMacSystemFont, "Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
  rounded: 'ui-rounded, "SF Pro Rounded", "Segoe UI Variable Display", system-ui, sans-serif',
  serif: 'ui-serif, Georgia, "Times New Roman", serif',
  mono: 'ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace',
};

/** The theme to draw with. Only "auto" follows the system. */
export const themeOf = (appearance: Settings["appearance"], prefersDark: boolean) =>
  appearance === "auto" ? (prefersDark ? "dark" : "light") : appearance;

/** Everything that only changes how the window looks. */
export function applyLook(root: HTMLElement, settings: Settings, prefersDark: boolean) {
  const { fontDesign, fontFamily, fontWeight, fontItalic, fontSize } = settings;
  const family = fontFamily ? `${JSON.stringify(fontFamily)}, ${designs[fontDesign]}` : designs[fontDesign];
  const style: Record<string, string> = {
    "--font-family": family,
    "--font-weight": String(fontFamily ? fontWeight : 400),
    "--font-style": fontFamily && fontItalic ? "italic" : "normal",
    "--font-size": `${fontSize}px`,
    "--align": settings.alignment,
  };
  for (const role of roles) style[`--${role}`] = colorOf(settings.colors[role] ?? defaultColors[role]);
  // Currencies and tags are units of a kind.
  style["--money"] = settings.colors.units ? style["--units"]! : colorOf("moneyPurple");
  style["--tag"] = style["--units"]!;
  for (const [name, value] of Object.entries(style)) root.style.setProperty(name, value);
  root.dataset.theme = themeOf(settings.appearance, prefersDark);
  root.dataset.surface = settings.surface;
  root.classList.toggle("no-sidebar", !settings.sidebar);
  root.classList.toggle("no-sidebar-button", settings.hideSidebarButton);
  root.classList.toggle("no-line-numbers", !settings.lineNumbers);
  root.classList.toggle("total-reserved", settings.showTotal && settings.reserveTotal);
}

export const colorOf = (color: string) => (color.startsWith("#") ? color : `var(--preset-${color})`);
