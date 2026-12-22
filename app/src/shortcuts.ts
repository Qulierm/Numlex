// Which key a shortcut means, whatever the keyboard layout.

const places: Record<string, string> = { Comma: ",", Backslash: "\\" };

/**
 * The key in lower case. Layouts without Latin letters, such as Russian, give
 * the letter on the same key of a US keyboard. Latin layouts keep their own.
 */
export function shortcutKey({ key, code }: Pick<KeyboardEvent, "key" | "code">): string {
  if (/^[\x00-\x7f]*$/.test(key)) return key.toLowerCase();
  const letter = /^Key([A-Z])$/.exec(code)?.[1];
  return letter?.toLowerCase() ?? places[code] ?? key.toLowerCase();
}
