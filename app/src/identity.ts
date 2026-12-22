// Every line keeps its ID while it is edited or moved by edits above it, so a
// link follows its source. The rules are those of `LineIdentity` in the Swift app.

import { invertedEffects } from "@codemirror/commands";
import {
  type ChangeSet,
  EditorState,
  MapMode,
  StateEffect,
  StateField,
  type Text,
  type Transaction,
} from "@codemirror/state";
import type { Link } from "./backend.ts";

/** Stands in the text for a link to another line's answer. */
export const MARKER = "\uFFFC";

export interface Identity {
  lineIds: readonly string[];
  links: readonly Link[];
}

export const newId = () => crypto.randomUUID();

/** Registers links whose markers the same transaction inserts. */
export const addLinks = StateEffect.define<readonly Link[]>();
const restore = StateEffect.define<Identity>();

const isBlank = (text: string) => !/[^ \t]/.test(text);

export function sound(content: string, { lineIds, links }: Identity): Identity {
  const count = content.split("\n").length;
  const isUsable = lineIds.length === count && new Set(lineIds).size === count;
  return {
    lineIds: isUsable ? lineIds : Array.from({ length: count }, newId),
    links: links.filter((link) => content[link.location] === MARKER),
  };
}

function mapLineIds(ids: readonly string[], before: Text, changes: ChangeSet): string[] {
  const result = [...ids];
  const edits: [number, number, Text][] = [];
  changes.iterChanges((from, to, _fromB, _toB, inserted) => edits.push([from, to, inserted]), true);
  // From the end, so the line numbers of the edits above stay true.
  for (const [from, to, inserted] of edits.reverse()) {
    const first = before.lineAt(from);
    const last = before.lineAt(to);
    const old = result.slice(first.number - 1, last.number);
    const added = inserted.lines;
    const next: (string | undefined)[] = Array(added).fill(undefined);
    const atStart = from === first.from;
    const tail = last.text.slice(to - last.from);
    const isDeletion = inserted.length === 0;
    if (old.length === added) {
      next.splice(0, added, ...old);
    } else if (from === to) {
      const addsLinesAbove =
        atStart && inserted.line(added).length === 0 && /[^\n]/.test(inserted.toString());
      const isPushedDown =
        isBlank(first.text.slice(0, from - first.from)) && (!isBlank(tail) || addsLinesAbove);
      next[isPushedDown ? added - 1 : 0] = old[0];
    } else if (isDeletion && atStart && (to === last.from || tail)) {
      next[0] = old.at(-1);
    } else if (!atStart) {
      next[0] = old[0];
      if (old.length > 1 && added > 1 && tail) next[added - 1] = old.at(-1);
    } else if (to === last.from && last.number > first.number) {
      next[added - 1] = old.at(-1);
    } else {
      alignUnchanged(before, first.number, old, inserted, tail, next);
    }
    result.splice(first.number - 1, old.length, ...next.map((id) => id ?? newId()));
  }
  return result;
}

/** Replaced whole lines keep their IDs where the text is the same. */
function alignUnchanged(
  before: Text,
  first: number,
  old: string[],
  inserted: Text,
  tail: string,
  next: (string | undefined)[],
) {
  const oldText = (i: number) => before.line(first + i).text;
  const newText = (i: number) => inserted.line(i + 1).text + (i === next.length - 1 ? tail : "");
  const most = Math.min(old.length, next.length);
  let top = 0;
  while (top < most && oldText(top) === newText(top)) {
    next[top] = old[top];
    top++;
  }
  for (let i = 1; i <= most - top; i++) {
    if (oldText(old.length - i) !== newText(next.length - i)) break;
    next[next.length - i] = old[old.length - i];
  }
}

function mapLinks(links: readonly Link[], tr: Transaction): Link[] {
  const kept: Link[] = [];
  const removed: Link[] = [];
  for (const link of links) {
    const location = tr.changes.mapPos(link.location, 1, MapMode.TrackAfter);
    if (location === null) removed.push(link);
    else kept.push({ ...link, location });
  }
  // Text dragged elsewhere is removed and inserted at once.
  if (removed.length > 0) {
    const inserted: number[] = [];
    tr.changes.iterChanges((_fromA, _toA, fromB, _toB, text) => {
      const marker = text.toString().matchAll(/\uFFFC/g);
      for (const match of marker) inserted.push(fromB + match.index);
    });
    const taken = new Set(kept.map((link) => link.location));
    const free = inserted.filter((location) => !taken.has(location));
    free.forEach((location, i) => {
      const link = removed[i];
      if (link) kept.push({ ...link, location });
    });
  }
  return kept;
}

export const identity = StateField.define<Identity>({
  create: () => ({ lineIds: [newId()], links: [] }),
  update(value, tr) {
    // Undo steps joined into one carry one effect each; the last is the oldest.
    const restored = tr.effects.filter((effect) => effect.is(restore)).at(-1);
    if (restored) return restored.value;
    const added = tr.effects.flatMap((effect) => (effect.is(addLinks) ? effect.value : []));
    if (!tr.docChanged && added.length === 0) return value;
    const links = [...mapLinks(value.links, tr), ...added];
    links.sort((a, b) => a.location - b.location);
    return { lineIds: mapLineIds(value.lineIds, tr.startState.doc, tr.changes), links };
  },
});

export const identityHistory = invertedEffects.of((tr) =>
  tr.docChanged ? [restore.of(tr.startState.field(identity))] : [],
);

/** What is copied: the selection or, without one, whole lines. */
export function copiedRanges(state: EditorState): { from: number; to: number }[] {
  const ranges = state.selection.ranges.filter((range) => !range.empty);
  if (ranges.length > 0) return ranges.map(({ from, to }) => ({ from, to }));
  const lines = new Map(state.selection.ranges.map(({ from }) => {
    const line = state.doc.lineAt(from);
    return [line.number, { from: line.from, to: line.to }];
  }));
  return [...lines.values()];
}

export function lineId(state: EditorState, line: number): string {
  return state.field(identity).lineIds[line - 1] ?? "";
}
