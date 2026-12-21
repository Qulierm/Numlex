// Several windows show the same sheets. Each one tells the store only what it
// changed itself and takes over what the others changed.

import type { Folder, Library, Sheet } from "./backend.ts";

export type SheetPatch = Partial<Sheet> & { id: string };

export interface Changes {
  added: Sheet[];
  /** Only the fields that changed. */
  changed: SheetPatch[];
  removed: string[];
  /** New and renamed folders. */
  folders: Folder[];
  removedFolders: string[];
  /** Only the settings that changed. */
  settings: Record<string, unknown>;
  selected: string | null;
}

const isSame = (a: unknown, b: unknown) => a === b || JSON.stringify(a) === JSON.stringify(b);

/** Fields that only make sense together. The IDs belong to the lines. */
const groups: (keyof Sheet)[][] = [
  ["content", "lineIds", "links"],
  ["title", "isTitleCustom"],
  ["folder"],
  ["createdAt"],
  ["modifiedAt"],
  ["highlights"],
  ["answerDisplay"],
];

const pick = (sheet: Sheet, keys: (keyof Sheet)[]): Partial<Sheet> =>
  Object.fromEntries(keys.map((key) => [key, sheet[key]]));

const changedGroups = (known: Sheet, own: Sheet) =>
  groups.filter((keys) => keys.some((key) => !isSame(known[key], own[key])));

export const textChanged = (known: Sheet | undefined, own: Sheet) =>
  !known || changedGroups(known, own).some((keys) => keys.includes("content"));

const byId = <T extends { id: string }>(items: T[]) => new Map(items.map((item) => [item.id, item]));

const asRecord = (settings: unknown) =>
  (settings && typeof settings === "object" ? settings : {}) as Record<string, unknown>;

/** What this window changed since the store last had `known`; nothing if it did not. */
export function changesSince(known: Library, own: Library): Changes | undefined {
  const sheets = byId(known.sheets);
  const folders = byId(known.folders);
  const settings = asRecord(known.settings);
  const kept = new Set([...own.sheets, ...own.folders].map(({ id }) => id));
  const changes: Changes = {
    added: own.sheets.filter(({ id }) => !sheets.has(id)),
    changed: own.sheets.flatMap((sheet) => {
      const before = sheets.get(sheet.id);
      const keys = before ? changedGroups(before, sheet).flat() : [];
      return keys.length > 0 ? [{ id: sheet.id, ...pick(sheet, keys) }] : [];
    }),
    removed: known.sheets.map(({ id }) => id).filter((id) => !kept.has(id)),
    folders: own.folders.filter((folder) => {
      const before = folders.get(folder.id);
      return !isSame(before?.title, folder.title) || !isSame(before?.icon ?? null, folder.icon ?? null);
    }),
    removedFolders: known.folders.map(({ id }) => id).filter((id) => !kept.has(id)),
    settings: Object.fromEntries(
      Object.entries(asRecord(own.settings)).filter(([key, value]) => !isSame(settings[key], value)),
    ),
    selected: own.selected,
  };
  const { selected, ...rest } = changes;
  const isChanged = selected !== known.selected || Object.values(rest).some((part) => Object.keys(part).length > 0);
  return isChanged ? changes : undefined;
}

/**
 * Takes over what is new in `fresh`. What this window changed and has not
 * saved yet stays. Every sheet and folder stays the same object.
 */
export function merge(known: Library, own: Library, fresh: Library) {
  const knownSheets = byId(known.sheets);
  const ownSheets = byId(own.sheets);
  const freshIds = new Set(fresh.sheets.map(({ id }) => id));
  own.sheets = [
    ...fresh.sheets.flatMap((theirs) => {
      const mine = ownSheets.get(theirs.id);
      const before = knownSheets.get(theirs.id);
      // Deleted here a moment ago.
      if (!mine) return before ? [] : [theirs];
      const unsaved = before ? changedGroups(before, mine) : groups;
      for (const keys of groups) if (!unsaved.includes(keys)) Object.assign(mine, pick(theirs, keys));
      return [mine];
    }),
    ...own.sheets.filter(({ id }) => !freshIds.has(id) && !knownSheets.has(id)),
  ];

  const knownFolders = byId(known.folders);
  const ownFolders = byId(own.folders);
  const freshFolders = new Set(fresh.folders.map(({ id }) => id));
  own.folders = [
    ...fresh.folders.flatMap((theirs) => {
      const mine = ownFolders.get(theirs.id);
      const before = knownFolders.get(theirs.id);
      if (!mine) return before ? [] : [theirs];
      if (before?.title === mine.title) mine.title = theirs.title;
      if ((before?.icon ?? null) === (mine.icon ?? null)) mine.icon = theirs.icon;
      return [mine];
    }),
    ...own.folders.filter(({ id }) => !freshFolders.has(id) && !knownFolders.has(id)),
  ];

  const before = asRecord(known.settings);
  const mine = asRecord(own.settings);
  own.settings = {
    ...mine,
    ...Object.fromEntries(
      Object.entries(asRecord(fresh.settings)).filter(([key]) => isSame(before[key], mine[key]) || !(key in mine)),
    ),
  };
}
