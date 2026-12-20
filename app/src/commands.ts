// Turning the caret line into a total command and back.

/** Splits at the first single `=` (not `==`, `!=`, `<=`, `>=`). */
export function assignmentSplit(line: string): { lhs: string; rhs: string } | null {
  for (let i = 0; i < line.length; i++) {
    if (line[i] !== "=") continue;
    const prev = line[i - 1] ?? "";
    const next = line[i + 1] ?? "";
    if (prev === "!" || prev === "<" || prev === ">" || prev === "=") continue;
    if (next === "=") continue;
    return { lhs: line.slice(0, i), rhs: line.slice(i + 1) };
  }
  return null;
}

const letter = /\p{L}/u;
const word = /^(?:[\p{L}\p{N}_]+)$/u;

/** The rule the evaluator uses for a natural, possibly multiword name. */
export function naturalName(raw: string): string | null {
  const text = raw.trim();
  if (!text || [...text].length > 40) return null;
  const words = text.split(/\s+/);
  if (words.length < 1 || words.length > 6) return null;
  for (const part of words) {
    const chars = [...part];
    if (chars.length < 1 || chars.length > 24) return null;
    if (!letter.test(chars[0]!)) return null;
    if (chars.some((c) => c.charCodeAt(0) < 128 ? !/[A-Za-z0-9_]/.test(c) : !word.test(c))) return null;
  }
  return words.join(" ");
}

export function validName(name: string): boolean {
  return /^[A-Za-z_]\w*$/.test(name) || naturalName(name) !== null;
}

/** Whether a line is an empty line or a strict, valid empty assignment. */
export function canAddTotal(line: string): boolean {
  if (line.trim() === "") return true;
  const split = assignmentSplit(line);
  if (!split) return false;
  return validName(split.lhs.trim()) && split.rhs.trim() === "";
}

export interface LineEdit {
  from: number;
  to: number;
  insert: string;
  /** Where the caret goes, from the start of the line. */
  caret: number;
}

/** Replaces an empty line or fills the right side of an empty assignment. */
export function totalPlan(line: string, command: string): LineEdit | null {
  if (!canAddTotal(line)) return null;
  if (line.trim() === "") return { from: 0, to: line.length, insert: command, caret: command.length };
  const split = assignmentSplit(line)!;
  const start = split.lhs.length + 1;
  const insert = ` ${command}`;
  return { from: start, to: line.length, insert, caret: start + insert.length };
}

/** Converts a subtotal or grand-total command line to its literal value. */
export function conversionPlan(line: string, literal: string): LineEdit | null {
  const split = assignmentSplit(line);
  if (split && validName(split.lhs.trim())) {
    const start = split.lhs.length + 1;
    const insert = ` ${literal}`;
    return { from: start, to: line.length, insert, caret: start + insert.length };
  }
  return { from: 0, to: line.length, insert: literal, caret: literal.length };
}
