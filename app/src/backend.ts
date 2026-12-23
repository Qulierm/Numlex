// The requests of `numlex-shell`.

import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { Changes } from "./shared.ts";

export interface Link {
  /** The ID of the line the link points at. */
  source: string;
  /** Its line number when the link was made. */
  labelLine: number;
  location: number;
}

export interface Highlight {
  lineId: string;
  color: string;
}

export interface AnswerFormat {
  lineId: string;
  decimalPlaces: number;
  notation?: string;
}

export interface Sheet {
  id: string;
  title: string;
  isTitleCustom: boolean;
  content: string;
  lineIds: string[];
  links: Link[];
  folder: string | null;
  createdAt: number;
  modifiedAt: number;
  highlights: Highlight[];
  answerDisplay: AnswerFormat[];
}

export interface Folder {
  id: string;
  title: string;
  icon?: string | null;
}

export interface Library {
  version: number;
  sheets: Sheet[];
  folders: Folder[];
  selected: string | null;
  settings: unknown;
}

export type Issue = { kind: "recovered"; backup: string } | { kind: "unreadable" } | null;

export interface Row {
  text?: string;
  /** The answer in full where `text` is shortened. */
  copy?: string;
  /** With fewer decimals, where there is no room for all. */
  short?: string;
  note?:
    | { kind: "ratesUnavailable" }
    | { kind: "weatherUnavailable" }
    | { kind: "locationUnavailable" }
    | { kind: "broken"; line: number };
  isTotal: boolean;
  isDivider: boolean;
  isLinkable: boolean;
  isAmount: boolean;
  spans: [role: string, start: number, end: number][];
  isSubtotal: boolean;
  isGrandTotal: boolean;
  /** The full literal shown when converting this total row to a normal line. */
  literal?: string;
  /** The line's highlight color. */
  highlight?: string;
  /** Whether the answer menu offers rounding and number formats. */
  allowsPrecision: boolean;
  allowsNotation: boolean;
  allowsFraction: boolean;
  allowsCustom: boolean;
  /** This line's own format override, when it has one. */
  overrideDecimalPlaces?: number;
  overrideNotation?: string;
}

export interface QueryNeed {
  key: string;
  display: string;
  geocodeUrl: string;
  stale: boolean;
}

export interface WeatherUpdate {
  key: string;
  display: string;
  geocode: unknown;
  forecast: unknown;
}

export interface GeoUpdate {
  key: string;
  display: string;
  geocode: unknown;
}

export interface View {
  rows: Row[];
  links: { location: number; text: string | null; line: number }[];
  total: string | null;
  /** With fewer decimals, where there is no room for all. */
  shortTotal: string | null;
  title: string | null;
  /** Formatting of the lines just typed, as changes to the sent text. */
  edits: { from: number; to: number; insert: string }[];
  /** UTF-16 ranges of variable uses and the declarations they name. */
  variableLinks: { usage: [number, number]; definition: [number, number] }[];
  weatherQueries: QueryNeed[];
  geoQueries: QueryNeed[];
}

export interface Environment {
  today: [number, number, number];
  decimalSeparator: string;
  groupingSeparator: string;
  region: string;
  decimalPlaces: number;
  showThousands: boolean;
  compact: boolean;
  presentation: {
    notation: string;
    pattern: string;
    maxDenominator: number;
    negative: string;
    currency: string;
  };
  localUnits: string | null;
  typing: {
    padOperators: boolean;
    replaceAsterisk: boolean;
    replaceBacktick: boolean;
    quickOperators: boolean;
    groupNumbers: boolean;
  };
  total: { statistic: string; includeLinked: boolean; includeVariables: boolean };
  constants: { name: string; value: string }[];
  units: { name: string; definition: string }[];
  tax: { preset: string; name: string; ratePercent: number | null };
  temporal: {
    hoursPerWorkday: number;
    holidayRegion: string;
    customTimeZones: { id: string; name: string; identifier: string }[];
    now: number;
    timeZone?: string;
    utcOffsetSeconds: number;
    localeRegion?: string;
    clockStyle?: string;
  };
}

export interface TemporalOptions {
  holidayRegions: string[];
}

export interface TaxPreset {
  region: string;
  name: string;
  ratePercent: number | null;
  note: string;
}

export interface RowPreview {
  status: string;
  text: string | null;
}

/** Typical answers, and what became of the constants and units. */
export interface Preview {
  number: string;
  large: string;
  negative: string;
  money: string;
  time: string;
  call: string;
  isPatternValid: boolean;
  constants: RowPreview[];
  units: RowPreview[];
}

export interface Face {
  weight: number;
  italic: boolean;
}

export interface Family {
  name: string;
  faces: Face[];
}

export interface Edit {
  sheet: string;
  content: string;
  lineIds: readonly string[];
  links: readonly Link[];
  modifiedAt: number | null;
  /** Lines to format, counted from 0. */
  typed: number[];
  environment: Environment;
}

export const inApp = isTauri();

/** Browser tabs tell each other about changes; in the app, Rust does. */
const tabs = inApp ? undefined : new BroadcastChannel("numlex");

/** Another window changed the sheets. */
export function onChange(run: () => void) {
  if (tabs) tabs.onmessage = run;
  else (window as unknown as { __numlexChanged?: () => void }).__numlexChanged = run;
}

async function send<T>(request: object): Promise<T> {
  if (inApp) return invoke<T>("request", { request });
  const response = await fetch("/request", { method: "POST", body: JSON.stringify(request) });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export const open = () =>
  send<{ library: Library; issue: Issue; ratesFetchedAt: number; welcome: boolean }>({ request: "open" });
export const welcomeDone = () => send<null>({ request: "welcomeDone" });
export const setAppIcon = (light: boolean) => invoke<void>("set_app_icon", { light });
export const newWindow = () =>
  inApp ? invoke<void>("new_window") : Promise.resolve(window.open(location.href, "_blank"));
export const setMenuLabels = (labels: Record<string, string>) =>
  inApp ? invoke<void>("set_menu_labels", { labels }) : Promise.resolve();
export const configureQuick = (menuBarIcon: boolean, shortcut: string, placement: string, labels: Record<string, string>) =>
  inApp ? invoke<boolean>("configure_quick", { menuBarIcon, shortcut, placement, labels }) : Promise.resolve(true);
export const hideQuick = () =>
  inApp ? invoke<void>("hide_quick_command") : Promise.resolve();
export const beginQuickDrag = () =>
  inApp ? invoke<void>("begin_quick_drag") : Promise.resolve();
export const moveQuickDrag = (dx: number, dy: number, color: string) =>
  inApp ? invoke<void>("move_quick_drag", { dx, dy, color }) : Promise.resolve();
export const endQuickDrag = () =>
  inApp ? invoke<void>("end_quick_drag") : Promise.resolve();
export interface UpdateInfo {
  available: boolean;
  /** This copy can replace itself. The others get the link. */
  installable: boolean;
  version: string;
  url: string | null;
  current: string;
}
export type UpdateStep = { event: "loaded"; percent: number } | { event: "ready" } | { event: "failed"; error: string };
export const checkUpdates = () => invoke<UpdateInfo>("check_updates");
export const downloadUpdate = (onStep: (step: UpdateStep) => void) =>
  invoke<void>("download_update", { progress: new Channel<UpdateStep>(onStep) });
export const cancelUpdate = () => invoke<void>("cancel_update");
/** Ends the app when it works. */
export const installUpdate = () => invoke<void>("install_update");

export interface Vault {
  id: string;
  name: string;
  path: string;
  state: "missing" | "outdated" | "current";
  /** Obsidian runs the plugin there. */
  enabled: boolean;
}

/** `null` when this build has no plugin inside. */
export const obsidianVaults = () => invoke<Vault[] | null>("obsidian_vaults");
export const installObsidianPlugin = (id: string) => invoke<void>("install_obsidian_plugin", { id });

export const printPage = () =>
  inApp ? invoke<void>("print_main") : Promise.resolve(window.print());
export const prepareDragFile = (name: string, content: string) =>
  invoke<string>("prepare_drag_file", { name, content });
export const removeDragFile = (path: string) =>
  invoke<void>("remove_drag_file", { path });
export const quick = (input: string, environment: Environment) =>
  send<Row | null>({ request: "quick", input, environment });
export const save = async (changes: Changes) => {
  await send<null>({ request: "save", changes });
  tabs?.postMessage("");
};
/** Fails when typed text cannot be written to disk. */
export const written = () => send<null>({ request: "written" });
/** Starts a new epoch for random values. */
export const recalc = () => send<null>({ request: "recalc" });
export const edit = async (edit: Edit) => {
  const view = await send<View>({ request: "edit", ...edit });
  if (edit.modifiedAt !== null) tabs?.postMessage("");
  return view;
};
export const preview = (environment: Environment) => send<Preview>({ request: "preview", environment });
/** The text with its numbers in the format in use. */
export const paste = (text: string, environment: Environment) =>
  send<string>({ request: "paste", text, environment });
export const weather = (updates: WeatherUpdate[]) => send<string[]>({ request: "weather", updates });
export const geo = (updates: GeoUpdate[]) => send<string[]>({ request: "geo", updates });
/** The selected sheet's answers that differ between two regional formats. */
export const regionPreview = (preview: {
  sheet: string;
  content: string;
  lineIds: readonly string[];
  links: readonly Link[];
  old: Environment;
  new: Environment;
}) => send<string[]>({ request: "regionPreview", ...preview });
export const fonts = () => send<Family[]>({ request: "fonts" });
export const taxPresets = () => send<TaxPreset[]>({ request: "taxPresets" });
export const temporalOptions = () => send<TemporalOptions>({ request: "temporalOptions" });
export const validateTimeZones = (zones: { id: string; name: string; identifier: string }[]) =>
  send<string[]>({ request: "validateTimeZones", zones });
export interface MacImport { sheets: Sheet[]; folders: Folder[] }
export const importMacOs = () => send<MacImport>({ request: "importMacOs" });

/** Opens an https address in the system browser. */
export const openUrl = (url: string) =>
  inApp ? invoke<void>("open_url", { url }) : Promise.resolve(window.open(url, "_blank", "noopener,noreferrer"));

export interface PickedSheet {
  name: string;
  content: string;
}

/** Opens a native picker (or a browser file input) and reads the file. */
export async function pickSheetFile(): Promise<PickedSheet | null> {
  if (inApp) return invoke<PickedSheet | null>("pick_sheet_file");
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".nlx,.json,application/json";
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return resolve(null);
      try {
        resolve({ name: file.name, content: await file.text() });
      } catch {
        resolve(null);
      }
    };
    input.oncancel = () => resolve(null);
    input.click();
  });
}

/** Asks where to save a sheet file and writes it. Null means cancelled. */
export async function saveSheetFile(name: string, content: string): Promise<string | null> {
  if (inApp) return invoke<string | null>("save_sheet_file", { name, content });
  const url = URL.createObjectURL(new Blob([content], { type: "application/json" }));
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = name;
  anchor.click();
  URL.revokeObjectURL(url);
  return name;
}

/** A request that never ends must not hold up the ones after it. */
export async function fetchJson(url: string): Promise<unknown> {
  // `AbortSignal.timeout` is missing in Safari 15.
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), 8000);
  try {
    const response = await fetch(url, { signal: stop.signal });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return await response.json();
  } finally {
    clearTimeout(timer);
  }
}

const HOUR = 3_600_000;
const MINUTE = 60_000;

/** Downloads exchange rates every hour. `fetchedAt` is in seconds. */
export function keepRatesFresh(fetchedAt: number, changed: () => void) {
  let due = fetchedAt * 1000 + HOUR;
  const refresh = async () => {
    if (Date.now() < due) return;
    due = Date.now() + MINUTE;
    try {
      const document = await fetchJson("https://open.er-api.com/v6/latest/USD");
      const isUsable = await send<boolean>({ request: "rates", document });
      if (!isUsable) return;
      due = Date.now() + HOUR;
      changed();
    } catch {
      // Offline: the cached rates stay, and the next minute tries again.
    }
  };
  void refresh();
  setInterval(refresh, MINUTE);
}
