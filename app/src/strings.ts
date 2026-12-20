// Interface texts in the six languages of the Swift app, taken from it.

import tables from "./strings.json";

export type Language = keyof typeof tables;
export type Key = Exclude<keyof typeof tables.en, "lines">;

export const languages: Record<Language, string> = {
  en: "English",
  ru: "Русский",
  de: "Deutsch",
  fr: "Français",
  it: "Italiano",
  zh: "中文",
};

let language: Language = "en";

export function setLanguage(chosen: string) {
  const system = navigator.languages.map((tag) => tag.slice(0, 2));
  const wanted = [chosen, ...system].find((tag): tag is Language => tag in tables);
  language = wanted ?? "en";
  document.documentElement.lang = language;
}

export const currentLanguage = () => language;

export const t = (key: Key): string => tables[language][key];

export function lineCount(n: number): string {
  const forms: Partial<Record<Intl.LDMLPluralRule, string>> & { other: string } = tables[language].lines;
  const form = forms[new Intl.PluralRules(language).select(n)] ?? forms.other;
  return form.replace("{n}", n.toLocaleString(language));
}
