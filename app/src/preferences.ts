// The settings dialog: sections on the left, their settings on the right.

import { version } from "../package.json";
import * as backend from "./backend.ts";
import type { Face, Family, Preview, RowPreview, TaxPreset } from "./backend.ts";
import { dot, el, icon, isMac, shortcut } from "./dom.ts";
import { type Item, openMenu } from "./menu.ts";
import { fadeIn, fadeOut } from "./motion.ts";
import {
  type Amount,
  type Choice,
  colorOf,
  defaultColors,
  denominators,
  environment,
  limits,
  type NamedRow,
  separator,
  options,
  presets,
  type Role,
  roles,
  type Settings,
  type Switch,
  within,
} from "./settings.ts";
import { type Key, languages, t } from "./strings.ts";

type Section = "general" | "notebook" | "editing" | "numbers" | "dates" | "styling" | "constants";
const sections: [Section, Key][] = [
  ["general", "settingsGeneral"],
  ["notebook", "settingsNotebook"],
  ["editing", "settingsEditing"],
  ["numbers", "settingsNumbers"],
  ["dates", "settingsDatesTimes"],
  ["styling", "settingsStyling"],
  ["constants", "settingsConstants"],
];
/** The dialog opens where it was left. */
let section: Section = "general";

const MAX_ROWS = 100;

/** `current` gives the settings as they are, `apply` makes new ones work. */
export function openSettings(
  current: () => Settings,
  apply: (settings: Settings) => void,
  regionChange?: (old: ReturnType<typeof environment>, next: ReturnType<typeof environment>) => Promise<string[]>,
  migrate?: () => Promise<number>,
) {
  let settings = current();
  let families: Family[] = [];
  let taxPresets: TaxPreset[] = [];
  let holidayRegions: string[] = [];
  let zoneStatusSetters: ((state: string) => void)[] = [];
  let zoneRequest = 0;
  let recordingQuick = false;
  let stopQuickRecording: (() => void) | null = null;
  let showPreview: ((preview: Preview) => void)[] = [];
  let asked = 0;

  const refreshZones = () => {
    const request = ++zoneRequest;
    const zones = settings.customTimeZones;
    backend.validateTimeZones(zones).then((states) => {
      if (request !== zoneRequest) return;
      zoneStatusSetters.forEach((setState, i) => setState(states[i] ?? "empty"));
    }).catch((error) => console.error("No timezone check:", error));
  };
  const zoneText: Record<string, string> = {
    empty: "",
    incomplete: t("timezonesStatusIncomplete"),
    invalidName: t("timezonesStatusInvalidName"),
    duplicate: t("timezonesStatusDuplicate"),
    builtInCollision: t("timezonesStatusBuiltInCollision"),
    unknownZone: t("timezonesStatusUnknownZone"),
    active: t("timezonesStatusActive"),
  };

  const page = el("div", { class: "page" });
  const nav = el("nav", { "aria-label": t("settings") });
  const dialog = el("dialog", { class: "settings", tabindex: -1 }, nav, page);

  const refresh = async () => {
    const number = ++asked;
    if (showPreview.length === 0) return;
    try {
      const preview = await backend.preview(environment(settings));
      if (number === asked) for (const show of showPreview) show(preview);
    } catch (error) {
      console.error("No preview:", error);
    }
  };

  /** Fields keep their focus and caret: they are not drawn again. */
  const change = (next: Partial<Settings>) => {
    settings = { ...current(), ...next };
    apply(settings);
    void refresh();
  };
  const set = (next: Partial<Settings>) => {
    change(next);
    redraw();
  };
  const redraw = () => {
    const controls = () => [...page.querySelectorAll<HTMLElement>("input, button")];
    const at = controls().indexOf(document.activeElement as HTMLElement);
    draw();
    if (at >= 0) controls()[at]?.focus({ preventScroll: true });
  };

  // Controls

  const row = (title: string, control: HTMLElement, caption = "") =>
    el("div", { class: "row" }, label(title, caption), control);
  const label = (title: string, caption: string) =>
    el("div", { class: "label" }, el("span", {}, title), caption && el("small", {}, caption));

  const toggle = (title: string, key: Switch, caption = "") => {
    const box = el("input", {
      type: "checkbox",
      role: "switch",
      "aria-label": title,
      // Drawing again would cut the movement of the switch short.
      onchange: () => {
        change({ [key]: box.checked });
        if (key === "showTotal") setTimeout(redraw, 140);
      },
    });
    box.checked = settings[key];
    return el("label", { class: "row" }, label(title, caption), box);
  };

  /** All the choices side by side. */
  const segments = <K extends Choice>(title: string, key: K, names: Record<Settings[K], string>) =>
    el("div", { class: "segments", role: "radiogroup", "aria-label": title },
      ...options(key).map((value) => {
        const radio = el("input", { type: "radio", name: key, value, onchange: () => change({ [key]: value }) });
        radio.checked = settings[key] === value;
        return el("label", { class: "segment" }, radio, names[value as Settings[K]]);
      }));

  interface Option {
    title: string;
    detail?: string;
    color?: string;
    isChosen: boolean;
    choose: () => void;
  }
  /** A button that opens a list. */
  const picker = (title: string, list: Option[], shown = list.find((option) => option.isChosen)?.title ?? "") => {
    const color = list.find((option) => option.isChosen)?.color;
    return el("button", {
      class: "button picker",
      "aria-haspopup": "menu",
      "aria-label": `${title}: ${shown}`,
      onclick: (event: MouseEvent) => {
        const items = list.map(({ title, detail, color, isChosen, choose }): Item => ({
          title, detail, color, isChecked: isChosen, run: choose,
        }));
        openMenu(event, items, event.currentTarget as HTMLElement);
      },
    }, color && dot(color), el("span", { class: "name" }, shown), icon("chevron"));
  };

  const pick = <K extends Choice>(
    title: string,
    key: K,
    names: Record<Settings[K], string>,
    details?: Record<Settings[K], string>,
  ) =>
    picker(title, options(key).map((value) => ({
      title: names[value as Settings[K]],
      detail: details?.[value as Settings[K]],
      isChosen: settings[key] === value,
      choose: () => set({ [key]: value }),
    })));

  const stepper = (title: string, key: Amount, step = 1) => {
    const value = settings[key];
    const [low, high] = limits(key);
    const button = (name: "minus" | "plus", next: number) =>
      el("button", {
        "aria-label": `${title}: ${within(next, low, high)}`,
        // Not `disabled`, which would take the focus away at the end.
        "aria-disabled": next < low || next > high ? "true" : undefined,
        onclick: () => set({ [key]: within(next, low, high) }),
      }, icon(name));
    return el("div", { class: "stepper", role: "group", "aria-label": title },
      button("minus", value - step), el("output", {}, String(value)), button("plus", value + step));
  };

  const group = (title: string, ...rows: (HTMLElement | false)[]) =>
    el("section", {}, title && el("h3", {}, title), ...rows);

  const sample = (title: string, read: (preview: Preview) => string) => {
    const output = el("output", {});
    showPreview.push((preview) => (output.textContent = read(preview)));
    return row(title, output);
  };

  const regionNames: Record<Settings["region"], string> = {
    system: t("regionSystem"),
    standard: t("regionStandard"),
    northAmerica: t("regionNorthAmerica"),
    westernEurope: t("regionWesternEurope"),
    easternEurope: t("regionEasternEurope"),
  };
  const regionDetails: Record<Settings["region"], string> = {
    system: "",
    standard: "1,234.56",
    northAmerica: "1,234.56",
    westernEurope: "1.234,56",
    easternEurope: "1 234,56",
  };
  const chooseRegion = async (value: Settings["region"]) => {
    if (value === settings.region) return;
    let examples: string[] = [];
    if (regionChange) {
      try {
        examples = await regionChange(environment(settings), environment({ ...settings, region: value }));
      } catch {
        examples = [];
      }
    }
    if (examples.length === 0) {
      set({ region: value });
      return;
    }
    const warning = el("dialog", { class: "message region-warning", "aria-label": t("regionConfirmTitle") },
      el("h2", {}, t("regionConfirmTitle")),
      el("p", {}, t("regionConfirmBody")),
      el("pre", {}, examples.join("\n")),
      el("footer", {},
        el("button", { class: "button", onclick: () => warning.close() }, t("regionCancel")),
        el("button", {
          class: "button primary",
          onclick: () => {
            warning.close();
            set({ region: value });
          },
        }, t("regionApply")),
      ),
    );
    warning.addEventListener("close", () => warning.remove());
    document.body.append(warning);
    warning.showModal();
  };

  // Pages

  const pages: Record<Section, () => (HTMLElement | false)[]> = {
    general: () => [
      group("",
        row(t("language"), picker(t("language"), [["auto", t("appearanceAuto")], ...Object.entries(languages)]
          .map(([value, title]) => ({
            title: title!,
            isChosen: settings.language === value,
            choose: () => set({ language: value! }),
          })))),
        row(t("appearance"), segments(t("appearance"), "appearance", {
          auto: t("appearanceAuto"),
          light: t("appearanceLight"),
          dark: t("appearanceDark"),
        })),
        row(t("appIcon"), pick(t("appIcon"), "appIcon", {
          dark: t("appIconDark"),
          light: t("appIconLight"),
        })),
      ),
      group(t("sheetsGroup"),
        row(t("launch"), pick(t("launch"), "launch", { last: t("launchLast"), new: t("launchNew") })),
        row(t("newSheetStart"), pick(t("newSheetStart"), "newSheetStart",
          { line: t("startLine"), heading: t("startHeading") }), t("newSheetStartCap")),
        row(t("sort"), pick(t("sort"), "sort",
          { edited: t("sortEdited"), created: t("sortCreated"), name: t("sortName") })),
      ),
      group("",
        row(t("commandN"), pick(t("commandN"), "commandN", {
          sheet: t("commandNNewSheet"), window: t("commandNNewWindow"),
        }), t("commandNCap")),
      ),
      quickSection(),
      taxSection(),
      updatesSection(),
      migrate ? group(t("importMacTitle"),
        row(t("importMac"), el("button", {
          class: "button",
          onclick: () => {
            void migrate().then((count) => showMessage(
              t("importMacTitle"),
              count > 0 ? t("importMacDone").replace("{n}", String(count)) : t("importMacNone"),
            )).catch(() => showMessage(t("importMacTitle"), t("importMacNone")));
          },
        }, t("importMac")), t("importMacCap"))) : false,
      el("div", { class: "about" },
        el("button", {
          class: "button",
          onclick: () => void backend.openUrl("https://numlex.tech/docs/"),
        }, t("documentation")),
        el("p", { class: "version" }, `Numlex Desktop · ${t("version").replace("{n}", version)}`),
      ),
    ],

    notebook: () => [
      group("",
        toggle(t("lineNumbers"), "lineNumbers"),
        toggle(t("hideSidebarButton"), "hideSidebarButton",
          t("hideSidebarButtonCap").replace("{key}", shortcut("\\"))),
      ),
      group(t("floatingTotal"),
        toggle(t("showTotalBar"), "showTotal"),
        settings.showTotal && row(t("total"), pick(t("total"), "statistic", statisticNames())),
        settings.showTotal && toggle(t("reserveTotal"), "reserveTotal", t("reserveTotalCap")),
        settings.showTotal && toggle(t("totalLinked"), "totalLinked", t("totalLinkedCap")),
        settings.showTotal && toggle(t("totalVariables"), "totalVariables", t("totalVariablesCap")),
      ),
    ],

    editing: () => [
      group(t("operators"),
        toggle(t("padOperators"), "padOperators", t("padOperatorsCap")),
        toggle(t("replaceAsterisk"), "replaceAsterisk", t("replaceAsteriskCap")),
        toggle(t("replaceBacktick"), "replaceBacktick", t("replaceBacktickCap")),
        toggle(t("quickOperators"), "quickOperators", t("quickOperatorsCap")),
      ),
      group(t("insertions"),
        toggle(t("groupNumbers"), "groupNumbers", t("groupNumbersCap")),
        toggle(t("continueAnswer"), "continueAnswer", t("continueAnswerCap")),
      ),
      group(t("pasting"), toggle(t("convertOnPaste"), "convertOnPaste", t("convertOnPasteCap"))),
    ],

    numbers: () => [
      group("",
        row(t("region"), picker(t("region"), options("region").map((value) => ({
          title: regionNames[value],
          detail: regionDetails[value] || undefined,
          isChosen: settings.region === value,
          choose: () => { void chooseRegion(value); },
        })))),
        sample(t("example"), ({ large, call }) => `${large}   ${call}`),
      ),
      group(t("answers"),
        row(t("rounding"), stepper(t("rounding"), "decimalPlaces"), t("decimalPlaces")),
        toggle(t("grouping"), "showThousands"),
        toggle(t("compact"), "compact", t("compactCap")),
        row(t("notation"), pick(t("notation"), "notation", {
          automatic: t("automatic"),
          decimal: t("decimal"),
          scientific: t("scientific"),
          engineering: t("engineering"),
          fraction: t("fraction"),
          timespan: t("timespan"),
          custom: t("custom"),
        })),
        settings.notation === "fraction" && row(t("maxDenominator"), picker(t("maxDenominator"),
          denominators.map((n) => ({
            title: `1/${n}`,
            isChosen: settings.maxDenominator === n,
            choose: () => set({ maxDenominator: n }),
          })))),
        settings.notation === "custom" && patternField(),
        row(t("negative"), pick(t("negative"), "negative",
          { minus: "-123", parentheses: "(123)", trailingMinus: "123-" })),
        row(t("currency"), pick(t("currency"), "currency",
          { before: "$123", beforeSpaced: "$ 123", after: "123$", afterSpaced: "123 $" })),
        sample(t("preview"), ({ number, negative, money, time }) =>
          [number, negative, money, time].join("   ")),
      ),
      group("", row(t("localUnits"), pick(t("localUnits"), "localUnits",
        { off: t("off"), metric: t("metric"), us: t("us"), uk: t("uk") }), t("localUnitsCap"))),
    ],

    dates: () => datesPage(),

    styling: () => [
      previewSheet(),
      group(t("typography"),
        row(t("font"), fontPicker()),
        facePicker(),
        row(t("fontSize"), stepper(t("fontSize"), "fontSize")),
      ),
      group(t("answerColumn"),
        row(t("width"), stepper(t("width"), "answersWidth", 10)),
        row(t("alignment"), segments(t("alignment"), "alignment", { left: t("left"), right: t("right") })),
        row(t("surface"), pick(t("surface"), "surface", {
          neutral: t("surfaceNeutral"),
          sand: t("surfaceSand"),
          slate: t("surfaceSlate"),
          sage: t("surfaceSage"),
          blush: t("surfaceBlush"),
        })),
      ),
      group(t("colors"),
        ...roles.map(colorRow),
        Object.keys(settings.colors).length > 0 && el("div", { class: "row end" },
          el("button", { class: "button", onclick: () => set({ colors: {} }) }, t("resetColors"))),
      ),
    ],

    constants: () => [
      table("constants", t("constants"), t("constantsIntro"), [t("value"), "12 * rent"], t("addConstant"),
        t("deleteConstant"), (preview) => preview.constants),
      table("units", t("units"), t("unitsIntro"), [t("definition"), "12 feet"], t("addUnit"),
        t("deleteUnit"), (preview) => preview.units),
    ],
  };

  function shortcutPart(part: string, key: string): string {
    if (isMac) {
      return {
        Control: "⌃", Alt: "⌥", Shift: "⇧", Command: "⌘", CommandOrControl: "⌘",
        Space: "Space", Enter: "↩", Tab: "⇥", Backspace: "⌫", Escape: "⎋",
        Delete: "⌦", Up: "↑", Down: "↓", Left: "←", Right: "→",
      }[part] ?? part;
    }
    return {
      CommandOrControl: "Ctrl", Command: "Win", Control: "Ctrl", Alt: "Alt", Shift: "Shift",
    }[part] ?? part;
  }
  function shortcutLabel(accelerator: string): string {
    if (!accelerator) return t("quickShortcutOff");
    const parts = accelerator.split("+").map((part) => shortcutPart(part, part));
    return isMac ? parts.join("") : parts.join("+");
  }
  function shortcutFromEvent(event: KeyboardEvent): string | null | "" {
    if (event.key === "Escape") return null;
    if (event.key === "Backspace" || event.key === "Delete") return "";
    if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) return null;
    const code = event.code;
    const functionKey = /^F([1-9]|1[0-9]|20)$/.test(code);
    if (!(event.metaKey || event.ctrlKey || event.altKey || functionKey)) return null;
    const parts: string[] = [];
    if (event.ctrlKey) parts.push("Control");
    if (event.altKey) parts.push("Alt");
    if (event.shiftKey) parts.push("Shift");
    if (event.metaKey) parts.push(isMac ? "Command" : "Super");
    let key = "";
    if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
    else if (/^Digit[0-9]$/.test(code)) key = code.slice(5);
    else if (functionKey) key = code;
    else key = {
      Space: "Space", Enter: "Enter", Tab: "Tab", Backspace: "Backspace", Delete: "Delete",
      ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
      Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\",
      Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/", Backquote: "`",
    }[code] ?? "";
    if (!key) return null;
    return [...parts, key].join("+");
  }

  function updatesSection() {
    const button = el("button", {
      class: "button",
      onclick: () => {
        button.disabled = true;
        void checkForUpdates().finally(() => { button.disabled = false; });
      },
    }, t("updatesCheckNow"));
    return group(t("updatesGroup"),
      toggle(t("updatesAuto"), "updatesAuto", t("updatesAutoCap")),
      row(t("updatesCheckNow"), button),
    );
  }

  function quickSection() {
    const record = () => {
      if (recordingQuick) return;
      stopQuickRecording?.();
      recordingQuick = true;
      redraw();
      const onKey = (event: KeyboardEvent) => {
        event.preventDefault();
        event.stopPropagation();
        const shortcut = shortcutFromEvent(event);
        if (shortcut === null) {
          if (event.key === "Escape") finish(settings.quickShortcut);
          return;
        }
        finish(shortcut);
      };
      const finish = (accelerator: string) => {
        stopQuickRecording?.();
        stopQuickRecording = null;
        recordingQuick = false;
        set({ quickShortcut: accelerator });
      };
      window.addEventListener("keydown", onKey, true);
      stopQuickRecording = () => window.removeEventListener("keydown", onKey, true);
    };
    const button = el("button", {
      class: "button shortcut",
      "aria-label": t("quickShortcut"),
      onclick: record,
    }, recordingQuick ? t("quickShortcutRecording") : shortcutLabel(settings.quickShortcut));
    return group(t("quickGroup"),
      toggle(t("quickMenuBarIcon"), "quickMenuBarIcon", t("quickMenuBarIconCap")),
      toggle(t("quickKeepInput"), "quickKeepInput", t("quickKeepInputCap")),
      row(t("quickPlacement"), pick(t("quickPlacement"), "quickPlacement", {
        remembered: t("quickPlacementRemembered"), centered: t("quickPlacementCentered"),
      }), t("quickPlacementCap")),
      row(t("quickShortcut"), button, recordingQuick ? t("quickShortcutRecordHint") : t("quickShortcutCap")),
    );
  }

  function taxSection() {
    const field = (label: string, value: string, maxlength: number, change: (text: string) => void, className = "field") => {
      const input = el("input", {
        class: className,
        "aria-label": label,
        maxlength,
        spellcheck: "false",
        autocorrect: "off",
        autocapitalize: "off",
        oninput: () => change(input.value),
      });
      input.value = value;
      return input;
    };
    const taxPreset = () => {
      const rate = (value: number | null) => value === null ? "" :
        ` ${String(Number(value.toFixed(4))).replace(".", separator("decimal"))}%`;
      return picker(t("taxPreset"), [
        { title: t("taxCustom"), isChosen: settings.taxPreset === "", choose: () => set({ taxPreset: "" }) },
        ...taxPresets.map((preset) => ({
          title: `${preset.region} — ${preset.name}${rate(preset.ratePercent)}`,
          detail: preset.note,
          isChosen: settings.taxPreset === preset.region,
          choose: () => {
            set({
              taxPreset: preset.region,
              taxName: preset.name,
              taxRate: preset.ratePercent === null ? "" : String(Number(preset.ratePercent.toFixed(4))),
            });
          },
        })),
      ]);
    };
    return group(t("taxGroup"),
      row(t("taxPreset"), taxPreset(), t("taxPresetCap")),
      row(t("taxName"), field(t("taxName"), settings.taxName, 40, (value) => change({ taxName: value })), t("taxNameCap")),
      row(t("taxRate"), el("div", { class: "tax-rate" },
        field(t("taxRate"), settings.taxRate, 12, (value) => change({ taxRate: value }), "field short"), "%"),
        t("taxRateCap")),
    );
  }

  function datesPage(): (HTMLElement | false)[] {
    const input = (label: string, value: string, maxlength: number, change: (text: string) => void, className = "field") => {
      const field = el("input", {
        class: className,
        "aria-label": label,
        maxlength,
        spellcheck: "false",
        autocorrect: "off",
        autocapitalize: "off",
        oninput: () => change(field.value),
      });
      field.value = value;
      return field;
    };
    const regions = new Intl.DisplayNames(["en"], { type: "region" });
    const hours = row(t("hoursPerWorkdayLabel"),
      input(t("hoursPerWorkdayLabel"), settings.workHours, 10, (value) => change({ workHours: value }), "field short"),
      t("hoursPerWorkdayCap"));
    const zoneRows = settings.customTimeZones.map((zone, index) => {
      const update = (patch: Partial<typeof zone>) => {
        const customTimeZones = settings.customTimeZones.map((other, i) =>
          i === index ? { ...other, ...patch } : other);
        change({ customTimeZones });
        void refreshZones();
      };
      const status = el("small", { class: "zone-status", role: "status" });
      zoneStatusSetters.push((state) => {
        status.textContent = zoneText[state] ?? "";
        status.classList.toggle("problem", Boolean(state) && state !== "active" && state !== "empty");
      });
      return el("div", { class: "zone-row" },
        input(t("timezonesName"), zone.name, 60, (value) => update({ name: value })),
        input(t("timezonesIdentifier"), zone.identifier, 64, (value) => update({ identifier: value })),
        status,
        el("button", {
          class: "tool",
          "aria-label": `${t("timezonesDelete")}: ${zone.name}`,
          title: t("timezonesDelete"),
          onclick: () => set({ customTimeZones: settings.customTimeZones.filter((_, i) => i !== index) }),
        }, icon("close")),
      );
    });
    const addZone = () => {
      if (settings.customTimeZones.length >= 100) return;
      const taken = new Set(settings.customTimeZones.map((zone) => zone.name.trim().toLowerCase()));
      let number = 1;
      let name = "Alias";
      while (taken.has(name.toLowerCase())) {
        number += 1;
        name = `Alias ${number}`;
      }
      set({
        customTimeZones: [...settings.customTimeZones, { id: crypto.randomUUID(), name, identifier: "" }],
      });
      const rows = [...page.querySelectorAll<HTMLElement>(".zone-row")];
      rows.at(-1)?.querySelector<HTMLInputElement>("input")?.select();
    };
    return [
      group(t("datesTimesWork"),
        row(t("holidayRegionLabel"), picker(t("holidayRegionLabel"), [
          {
            title: t("holidayRegionAutomatic"),
            isChosen: settings.holidayRegion === "automatic",
            choose: () => set({ holidayRegion: "automatic" }),
          },
          ...holidayRegions.map((code) => ({
            title: `${code} — ${regions.of(code) ?? code}`,
            isChosen: settings.holidayRegion === code,
            choose: () => set({ holidayRegion: code }),
          })),
        ]), t("holidayRegionCap")),
        hours,
      ),
      group(t("timezonesGroup"),
        el("p", { class: "intro" }, t("timezonesIntro")),
        settings.customTimeZones.length === 0
          ? el("p", { class: "empty" }, `${t("timezonesEmptyTitle")}. ${t("timezonesEmptyCap")}`)
          : el("div", { class: "zone-list" }, ...zoneRows),
        el("button", {
          class: "button",
          disabled: settings.customTimeZones.length >= 100,
          onclick: addZone,
        }, icon("plus"), t("timezonesAdd")),
      ),
    ];
  }

  function patternField() {
    const field = el("input", {
      class: "field code",
      "aria-label": t("pattern"),
      spellcheck: "false",
      autocorrect: "off",
      autocapitalize: "off",
      maxlength: 96,
      oninput: () => change({ pattern: field.value }),
    });
    field.value = settings.pattern;
    const caption = el("small", {}, t("patternCap"));
    showPreview.push(({ isPatternValid }) => {
      field.toggleAttribute("aria-invalid", !isPatternValid);
      caption.classList.toggle("problem", !isPatternValid);
      caption.textContent = isPatternValid ? t("patternCap") : t("patternInvalid");
    });
    return el("div", { class: "row" }, el("div", { class: "label" }, el("span", {}, t("pattern")), caption), field);
  }

  function previewSheet() {
    const part = (role: string, text: string) => el("span", { class: role }, text);
    const line = (answer: string, ...parts: (HTMLElement | string)[]) =>
      [el("div", { class: "text" }, ...parts), el("div", { class: "result" }, answer)];
    return el("div", { class: "sample-sheet", "aria-hidden": "true" },
      ...line("", part("heading-marker", "# "), part("heading", "Numlex")),
      ...line("950", part("variable", "rent"), " ", part("operator", "="), " ", part("number", "950")),
      ...line("", part("label", "Hotel:")),
      ...line("240", part("number", "3"), " ", part("operator", "×"), " ", part("number", "80")),
      ...line("120 min", part("number", "2"), " ", part("unit", "h"), " ", part("specifier", "in"), " ", part("unit", "min")),
      ...line("", part("comment", "// 2026")),
    );
  }

  function fontPicker() {
    const { fontFamily, fontDesign } = settings;
    const designs = { system: t("fontSystem"), rounded: t("fontRounded"), serif: t("fontSerif"), mono: t("fontMono") };
    const built = options("fontDesign")
      // Only Apple systems come with one.
      .filter((design) => design !== "rounded" || isMac || fontDesign === design)
      .map((design) => ({
        title: designs[design],
        isChosen: !fontFamily && fontDesign === design,
        choose: () => set({ fontDesign: design, fontFamily: "", fontWeight: 400, fontItalic: false }),
      }));
    const installed = families.map(({ name, faces }) => ({
      title: name,
      isChosen: fontFamily === name,
      choose: () => {
        const face = closest(faces);
        set({ fontFamily: name, fontWeight: face.weight, fontItalic: face.italic });
      },
    }));
    const isMissing = fontFamily && families.length > 0 && !installed.some((font) => font.isChosen);
    const shown = fontFamily && (isMissing ? `${fontFamily} (${t("fontUnavailable")})` : fontFamily);
    return picker(t("font"), [...built, ...installed], shown || designs[fontDesign]);
  }

  const closest = (faces: Face[]): Face =>
    [...faces].sort((a, b) =>
      Number(a.italic) - Number(b.italic) || Math.abs(a.weight - 400) - Math.abs(b.weight - 400))[0]
      ?? { weight: 400, italic: false };

  function facePicker(): HTMLElement | false {
    const faces = families.find(({ name }) => name === settings.fontFamily)?.faces ?? [];
    if (faces.length < 2) return false;
    return row(t("fontFace"), picker(t("fontFace"), faces.map((face) => ({
      title: faceName(face),
      isChosen: face.weight === settings.fontWeight && face.italic === settings.fontItalic,
      choose: () => set({ fontWeight: face.weight, fontItalic: face.italic }),
    }))));
  }

  function colorRow(role: Role) {
    const title = t(`role${role[0]!.toUpperCase()}${role.slice(1)}` as Key);
    const chosen = settings.colors[role] ?? defaultColors[role];
    const isCustom = chosen.startsWith("#");
    const put = (color: string) => {
      const { [role]: _, ...others } = settings.colors;
      return { colors: color === defaultColors[role] ? others : { ...others, [role]: color } };
    };
    const custom = el("input", {
      type: "color",
      tabindex: -1,
      "aria-label": `${title}: ${t("customColor")}`,
      // Drawing again would close the system's color picker.
      oninput: () => {
        change(put(custom.value));
        button.querySelector<HTMLElement>(".dot")!.style.setProperty("--color", custom.value);
        button.querySelector(".name")!.textContent = custom.value;
      },
      onchange: () => set(put(custom.value)),
    });
    custom.value = isCustom ? chosen : "#888888";
    const list: Option[] = presets.map((preset) => ({
      title: t(`color${preset[0]!.toUpperCase()}${preset.slice(1)}` as Key),
      color: colorOf(preset),
      isChosen: chosen === preset,
      choose: () => set(put(preset)),
    }));
    list.push({
      title: t("custom"),
      color: isCustom ? chosen : "transparent",
      isChosen: isCustom,
      choose: () => custom.click(),
    });
    const button = picker(title, list, isCustom ? chosen : undefined);
    return row(title, el("div", { class: "color-picker" }, custom, button));
  }

  function table(
    key: "constants" | "units",
    title: string,
    intro: string,
    [valueTitle, example]: [string, string],
    add: string,
    remove: string,
    results: (preview: Preview) => RowPreview[],
  ) {
    const rows = settings[key];
    const edit = (index: number, next: Partial<NamedRow>) =>
      change({ [key]: settings[key].map((row, i) => (i === index ? { ...row, ...next } : row)) });
    const outputs: HTMLElement[] = [];
    showPreview.push((preview) => {
      results(preview).forEach((result, i) => {
        const output = outputs[i];
        if (!output) return;
        const problem = problemText(key, result.status);
        output.textContent = problem || (result.text ? `= ${result.text}` : "");
        output.classList.toggle("problem", problem !== "");
      });
    });
    const list = rows.map((row, i) => {
      const field = (name: keyof NamedRow, label: string, placeholder: string, length: number) => {
        const input = el("input", {
          class: "field",
          "aria-label": `${label} ${i + 1}`,
          placeholder,
          maxlength: length,
          spellcheck: "false",
          autocorrect: "off",
          autocapitalize: "off",
          oninput: () => edit(i, { [name]: input.value }),
        });
        input.value = row[name];
        return input;
      };
      const output = el("small", { role: "status" });
      outputs.push(output);
      return el("div", { class: "entry" },
        field("name", t("name"), t("name"), 60),
        field("value", valueTitle, i === 0 ? example : valueTitle, 256),
        el("button", {
          class: "tool",
          "aria-label": `${remove}: ${row.name}`,
          title: remove,
          onclick: () => set({ [key]: settings[key].filter((_, other) => other !== i) }),
        }, icon("close")),
        output);
    });
    return el("section", { class: "table", "data-table": key },
      el("h3", {}, title),
      el("p", {}, intro),
      ...list,
      rows.length < MAX_ROWS && el("button", {
        class: "button",
        onclick: () => {
          set({ [key]: [...settings[key], { name: "", value: "" }] });
          [...page.querySelectorAll<HTMLInputElement>(`[data-table=${key}] .entry`)].at(-1)?.querySelector("input")?.focus();
        },
      }, icon("plus"), add));
  }

  // Drawn again after a change, so the dialog speaks a new language at once.
  function draw() {
    showPreview = [];
    zoneStatusSetters = [];
    dialog.setAttribute("aria-label", t("settings"));
    nav.replaceChildren(
      el("h2", {}, t("settings")),
      ...sections.map(([id, title]) =>
        el("button", {
          "aria-current": id === section ? "page" : undefined,
          onclick: () => {
            section = id;
            draw();
            page.scrollTop = 0;
            fadeIn(page);
            nav.querySelector<HTMLElement>("[aria-current]")?.focus();
          },
        }, t(title))),
    );
    const scroll = page.scrollTop;
    const [, title] = sections.find(([id]) => id === section)!;
    page.replaceChildren(
      el("header", {},
        el("h2", {}, t(title)),
        el("button", { class: "tool", "aria-label": t("close"), title: t("close"), onclick: () => fadeOut(dialog) },
          icon("close")),
      ),
      ...pages[section]().filter((part) => part !== false),
    );
    page.scrollTop = scroll;
    if (section === "dates") void refreshZones();
    void refresh();
  }

  draw();
  dialog.addEventListener("pointerdown", (event) => {
    if (event.target === dialog) fadeOut(dialog);
  });
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    fadeOut(dialog);
  });
  dialog.addEventListener("close", () => {
    stopQuickRecording?.();
    stopQuickRecording = null;
    recordingQuick = false;
    dialog.remove();
    const isFilled = (row: NamedRow) => row.name.trim() !== "" || row.value.trim() !== "";
    const { constants, units } = settings;
    if (![...constants, ...units].every(isFilled)) {
      change({ constants: constants.filter(isFilled), units: units.filter(isFilled) });
    }
  });
  document.body.append(dialog);
  dialog.showModal();
  dialog.focus();
  backend.fonts().then((found) => {
    families = found;
    if (section === "styling" && dialog.open) draw();
  }).catch((error) => console.error("No fonts:", error));
  backend.taxPresets().then((found) => {
    taxPresets = found;
    if (section === "general" && dialog.open) draw();
  }).catch((error) => console.error("No tax presets:", error));
  backend.temporalOptions().then((found) => {
    holidayRegions = found.holidayRegions;
    if (section === "dates" && dialog.open) draw();
  }).catch((error) => console.error("No temporal options:", error));
}

let notifiedUpdate = "";

/** Checks the update feed; a silent background check only speaks when an update exists. */
export async function checkForUpdates(silent = false) {
  if (!backend.inApp) {
    if (!silent) showMessage(t("updatesCheckTitle"), t("updatesUnavailable"));
    return;
  }
  try {
    const info = await backend.checkUpdates();
    if (!info.available) {
      if (!silent) showMessage(t("updatesCheckTitle"), t("updatesUpToDate"));
      return;
    }
    if (silent && notifiedUpdate === info.version) return;
    notifiedUpdate = info.version;
    const dialog = el("dialog", { class: "message", "aria-label": t("updatesAvailableTitle") },
      el("h2", {}, t("updatesAvailableTitle")),
      el("p", {}, t("updatesAvailable").replace("{n}", info.version)),
      el("footer", {},
        el("button", { class: "button", onclick: () => dialog.close() }, t("updatesLater")),
        info.url && el("button", {
          class: "button primary",
          onclick: () => {
            dialog.close();
            void backend.openUrl(info.url!);
          },
        }, t("updatesDownload")),
      ),
    );
    dialog.addEventListener("close", () => dialog.remove());
    document.body.append(dialog);
    dialog.showModal();
  } catch {
    if (!silent) showMessage(t("updatesCheckTitle"), t("updatesCheckFailed"));
  }
}

export const statisticNames = (): Record<Settings["statistic"], string> => ({
  sum: t("sum"),
  average: t("average"),
  count: t("count"),
  median: t("median"),
});

const weights: Record<number, string> = {
  100: "Thin", 200: "ExtraLight", 300: "Light", 400: "Regular", 500: "Medium",
  600: "Semibold", 700: "Bold", 800: "ExtraBold", 900: "Black",
};

function faceName({ weight, italic }: Face): string {
  const name = weights[weight] ?? String(weight);
  return italic ? (weight === 400 ? "Italic" : `${name} Italic`) : name;
}

function problemText(key: "constants" | "units", status: string): string {
  if (status === "active" || status === "empty") return "";
  const prefix = key === "constants" ? "constant" : "unit";
  return t(`${prefix}${status[0]!.toUpperCase()}${status.slice(1)}` as Key);
}

export function showMessage(title: string, text: string) {
  const dialog = el("dialog", { class: "message", "aria-label": title },
    el("h2", {}, title),
    el("p", {}, text),
    el("footer", {}, el("button", { class: "button primary", onclick: () => fadeOut(dialog) }, t("ok"))),
  );
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
