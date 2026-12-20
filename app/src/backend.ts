// The requests of `numlex-shell`.

import { invoke, isTauri } from "@tauri-apps/api/core";

export interface Link {
  /** The ID of the line the link points at. */
  source: string;
  /** Its line number when the link was made. */
  labelLine: number;
  location: number;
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
}

export interface Folder {
  id: string;
  title: string;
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
  note?: { kind: "ratesUnavailable" } | { kind: "broken"; line: number };
  isTotal: boolean;
  isDivider: boolean;
  isLinkable: boolean;
  isAmount: boolean;
  spans: [role: string, start: number, end: number][];
}

export interface View {
  rows: Row[];
  links: { location: number; text: string | null; line: number }[];
  sum: string | null;
  title: string | null;
}

export interface Environment {
  today: [number, number, number];
  decimalSeparator: string;
  groupingSeparator: string;
  region: string;
  decimalPlaces: number;
  showThousands: boolean;
  compact: boolean;
}

export interface Edit {
  sheet: string;
  content: string;
  lineIds: readonly string[];
  links: readonly Link[];
  modifiedAt: number | null;
  environment: Environment;
}

export const inApp = isTauri();

async function send<T>(request: object): Promise<T> {
  if (inApp) return invoke<T>("request", { request });
  const response = await fetch("/request", { method: "POST", body: JSON.stringify(request) });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export const open = () =>
  send<{ library: Library; issue: Issue; ratesFetchedAt: number }>({ request: "open" });
export const save = (library: Library) => send<null>({ request: "save", library });
export const edit = (edit: Edit) => send<View>({ request: "edit", ...edit });

const HOUR = 3_600_000;
const MINUTE = 60_000;

/** Downloads exchange rates every hour. `fetchedAt` is in seconds. */
export function keepRatesFresh(fetchedAt: number, changed: () => void) {
  let due = fetchedAt * 1000 + HOUR;
  const refresh = async () => {
    if (Date.now() < due) return;
    due = Date.now() + MINUTE;
    try {
      const response = await fetch("https://open.er-api.com/v6/latest/USD", {
        signal: AbortSignal.timeout(8000),
      });
      const isUsable = await send<boolean>({ request: "rates", document: await response.json() });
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
