// A portable `.nlx` sheet: its text and local presentation metadata.

import type { Highlight, Sheet } from "./backend.ts";

export const SHEET_MARKER = "\uFFFC";
export const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const notations = ["automatic", "decimal", "scientific", "engineering", "fraction", "custom", "timespan"];
const colors = ["yellow", "orange", "green", "blue", "purple", "pink"];

export interface ImportedSheet {
  title: string;
  content: string;
  isTitleCustom: boolean;
  lineIds: string[];
  links: Sheet["links"];
  highlights: Highlight[];
  answerDisplay: NonNullable<Sheet["answerDisplay"]>;
}

function genericTitle(title: string): boolean {
  let base = title.trim();
  const at = base.lastIndexOf(" ");
  if (at > 0) {
    const tail = base.slice(at + 1);
    if (tail && /^\p{N}+$/u.test(tail)) base = base.slice(0, at);
  }
  return ["Sheet", "Лист", "Blatt", "Feuille", "Foglio", "工作表"].includes(base);
}

/** The `.nlx` document of one sheet. Folder and times are app-local. */
export function exportSheet(sheet: Sheet): string {
  const snapshot = {
    title: sheet.title,
    content: sheet.content,
    isTitleCustom: sheet.isTitleCustom,
    lineIDs: sheet.lineIds,
    references: (sheet.links ?? []).map((link) => ({
      id: crypto.randomUUID(),
      sourceLineID: link.source,
      labelLine: link.labelLine,
      location: link.location,
    })),
    answerDisplay: (sheet.answerDisplay ?? []).map((format) => ({
      lineID: format.lineId,
      decimalPlaces: format.decimalPlaces,
      ...(format.notation ? { notation: format.notation } : {}),
    })),
    highlights: (sheet.highlights ?? []).map((highlight) => ({
      lineID: highlight.lineId,
      color: highlight.color,
    })),
  };
  return `${JSON.stringify(snapshot, null, 2)}\n`;
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** A Finder-safe default name, following the Swift app's rule. */
export function suggestedFilename(title: string): string {
  let base = title.trim();
  if (base.toLowerCase().endsWith(".nlx")) {
    base = base.slice(0, -4).trim();
  }
  base = Array.from(base).map((c) => (c === "/" || c === ":" || /[\u0000-\u001f\u007f-\u009f]/.test(c) ? "-" : c)).join("");
  base = Array.from(base).slice(0, 120).join("");
  if (!base || base === "." || base === "..") base = "Sheet";
  else if (base.startsWith(".")) base = `-${base.slice(1)}`;
  return `${base}.nlx`;
}

/** Parses a `.nlx` file; nil when it is not a readable sheet. */
export function parseSheetFile(text: string): ImportedSheet | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObject(value) || typeof value.title !== "string" || typeof value.content !== "string") return null;
  const { title, content } = value;
  const count = content.split("\n").length;
  let lineIds: string[];
  const stored = value.lineIDs;
  if (Array.isArray(stored) && stored.length === count && stored.every((id) => typeof id === "string" && UUID.test(id))) {
    const seen = new Set<string>();
    lineIds = stored.map((id) => {
      if (seen.has(id)) return crypto.randomUUID();
      seen.add(id);
      return id;
    });
  } else {
    lineIds = Array.from({ length: count }, () => crypto.randomUUID());
  }
  const order = new Map<string, number>();
  lineIds.forEach((id, i) => { if (!order.has(id)) order.set(id, i); });

  const links: Sheet["links"] = [];
  if (Array.isArray(value.references)) {
    for (const item of value.references) {
      if (!isObject(item)) continue;
      const source = item.sourceLineID;
      const label = item.labelLine;
      const location = item.location;
      if (typeof source !== "string" || !UUID.test(source)) continue;
      if (typeof label !== "number" || !Number.isInteger(label)) continue;
      if (typeof location !== "number" || !Number.isInteger(location)) continue;
      if (location < 0 || location >= content.length || content[location] !== SHEET_MARKER) continue;
      links.push({ source, labelLine: label, location });
    }
    links.sort((a, b) => a.location - b.location);
  }

  const answerDisplay: ImportedSheet["answerDisplay"] = [];
  const seenFormat = new Set<string>();
  if (Array.isArray(value.answerDisplay)) {
    for (const item of value.answerDisplay) {
      if (!isObject(item) || typeof item.lineID !== "string" || !order.has(item.lineID)) continue;
      if (typeof item.decimalPlaces !== "number" || !Number.isInteger(item.decimalPlaces)) continue;
      if (seenFormat.has(item.lineID)) continue;
      seenFormat.add(item.lineID);
      const notation = typeof item.notation === "string" && notations.includes(item.notation) ? item.notation : undefined;
      answerDisplay.push({
        lineId: item.lineID,
        decimalPlaces: Math.min(10, Math.max(0, item.decimalPlaces)),
        ...(notation ? { notation } : {}),
      });
    }
    answerDisplay.sort((a, b) => order.get(a.lineId)! - order.get(b.lineId)!);
  }

  const highlights: Highlight[] = [];
  const seenHighlight = new Set<string>();
  if (Array.isArray(value.highlights)) {
    for (const item of value.highlights) {
      if (!isObject(item) || typeof item.lineID !== "string" || !order.has(item.lineID)) continue;
      if (typeof item.color !== "string" || !colors.includes(item.color)) continue;
      if (seenHighlight.has(item.lineID)) continue;
      seenHighlight.add(item.lineID);
      highlights.push({ lineId: item.lineID, color: item.color });
    }
    highlights.sort((a, b) => order.get(a.lineId)! - order.get(b.lineId)!);
  }

  const isTitleCustom = typeof value.isTitleCustom === "boolean" ? value.isTitleCustom : !genericTitle(title);
  return { title, content, isTitleCustom, lineIds, links, answerDisplay, highlights };
}
