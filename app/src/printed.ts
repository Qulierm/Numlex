// The parts of a line on paper: colored text, with links as their answers.

import type { Row, View } from "./backend.ts";

const MARKER = "\uFFFC";

export interface Printed {
  /** `null` for text without a color. */
  role: string | null;
  text: string;
}

/** What the links of every line show, from left to right. */
export function linkTexts(lines: string[], links: View["links"], broken: (line: number) => string): string[][] {
  const known = new Map(links.map((link) => [link.location, link]));
  let start = 0;
  return lines.map((line) => {
    const texts: string[] = [];
    for (let at = line.indexOf(MARKER); at >= 0; at = line.indexOf(MARKER, at + 1)) {
      const link = known.get(start + at);
      texts.push(link ? link.text ?? broken(link.line) : "?");
    }
    start += line.length + 1;
    return texts;
  });
}

export function printedLine(
  text: string,
  spans: Row["spans"],
  links: string[],
  syntax: boolean,
  hideHash: boolean,
): Printed[] {
  const parts: Printed[] = [];
  if (!syntax) {
    parts.push({ role: null, text });
  } else if (hideHash && text.startsWith("#")) {
    parts.push({ role: "heading", text: text.replace(/^#+\s?/, "") });
  } else {
    let at = 0;
    for (const [role, start, end] of [...spans].sort((a, b) => a[1] - b[1])) {
      if (start < at || end < start || end > text.length) continue;
      if (start > at) parts.push({ role: null, text: text.slice(at, start) });
      parts.push({ role, text: text.slice(start, end) });
      at = end;
    }
    if (at < text.length) parts.push({ role: null, text: text.slice(at) });
  }
  // Spans count the markers, so these are replaced last.
  const left = [...links];
  return parts.map((part) => ({ ...part, text: part.text.replaceAll(MARKER, () => left.shift() ?? "") }));
}
