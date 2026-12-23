// Finds the calculations in a note.

export interface Block {
  /** The lines between the fences, counted from 0; `to` is not one of them. */
  from: number;
  to: number;
}

const fence = /^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)[^`]*$/;

/** Every ```numlex block. One that is still open ends with the note. */
export function findBlocks(lines: Iterable<string>): Block[] {
  const blocks: Block[] = [];
  let open: { mark: string; from: number; isOurs: boolean } | undefined;
  let index = 0;
  for (const line of lines) {
    const match = fence.exec(line);
    if (!open) {
      if (match) open = { mark: match[1]!, from: index + 1, isOurs: match[2]!.toLowerCase() === "numlex" };
    } else if (closes(line, open.mark)) {
      if (open.isOurs) blocks.push({ from: open.from, to: index });
      open = undefined;
    }
    index++;
  }
  if (open?.isOurs) blocks.push({ from: open.from, to: index });
  return blocks;
}

function closes(line: string, mark: string): boolean {
  const text = line.trim();
  return text.length >= mark.length && [...text].every((sign) => sign === mark[0]) && /^ {0,3}\S/.test(line);
}

/** A name for the block that stays while the text around it changes. */
export const blockName = (path: string, order: number) => `${path}#${order}`;
