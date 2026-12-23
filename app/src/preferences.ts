// The settings dialog: sections on the left, their settings on the right.

import { version } from "../package.json";
import darkIcon from "../src-tauri/icons/app-icon-dark.png";
import lightIcon from "../src-tauri/icons/app-icon-light.png";
import * as backend from "./backend.ts";
import type { Face, Family, Preview, RowPreview, TaxPreset, Vault } from "./backend.ts";
import { dot, el, icon, type IconName, isMac, shortcut } from "./dom.ts";
import { type Item, openMenu } from "./menu.ts";
import { showMessage } from "./message.ts";
import { fadeIn, fadeOut } from "./motion.ts";
import {
  type Amount,
  type Choice,
  colorOf,
  type ColorPreset,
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
import { checkForUpdates } from "./updates.ts";

type Section = "general" | "notebook" | "editing" | "numbers" | "dates" | "styling" | "constants" | "obsidian" | "about";
const sections: [Section, Key, IconName][] = [
  ["general", "settingsGeneral", "gear"],
  ["notebook", "settingsNotebook", "book"],
  ["editing", "settingsEditing", "pencil"],
  ["numbers", "settingsNumbers", "hash"],
  ["dates", "settingsDatesTimes", "calendar"],
  ["styling", "settingsStyling", "paintbrush"],
  ["constants", "settingsConstants", "fn"],
  ["obsidian", "settingsObsidian", "gem"],
  ["about", "settingsAbout", "info"],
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
  /** Not read yet, or `null` when this build has no plugin. */
  let vaults: Vault[] | null | undefined;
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
    if (at >= 0 && document.documentElement.classList.contains("using-keyboard")) {
      controls()[at]?.focus({ preventScroll: true });
    }
  };

  // Controls

  const row = (title: string, control: HTMLElement, caption = "", symbol?: IconName) =>
    el("div", { class: "row" }, leading(title, caption, symbol), control);
  const leading = (title: string, caption: string, symbol?: IconName) =>
    symbol
      ? el("div", { class: "row-lead" }, el("span", { class: "row-icon", "aria-hidden": "true" }, icon(symbol)), label(title, caption))
      : label(title, caption);
  const label = (title: string, caption: string) =>
    el("div", { class: "label" }, el("span", {}, title), caption && el("small", {}, caption));

  const toggle = (title: string, key: Switch, caption = "", symbol?: IconName) => {
    const box = el("input", {
      type: "checkbox",
      role: "switch",
      "aria-label": title,
      // Drawing again would cut the movement of the switch short.
      onchange: () => {
        change({ [key]: box.checked });
        if (key === "showTotal") setTimeout(redraw, 260);
      },
    });
    box.checked = settings[key];
    return el("label", { class: "row" }, leading(title, caption, symbol), box);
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

  // Texts taken from the macOS app name its keys.
  const commandN = t("commandN").replace("⌘N", shortcut("N"));
  const recordHint = isMac
    ? t("quickShortcutRecordHint")
    : t("quickShortcutRecordHint").replace("⌘", "Ctrl").replace("⌥", "Alt").replace("⌃", "Win");
  const quickIcon = t(isMac ? "quickMenuBarIcon" : "quickTrayIcon");

  // Pages

  const pages: Record<Section, () => (HTMLElement | false)[]> = {
    general: () => [
      group("",
        row(t("language"), picker(t("language"), [["auto", t("appearanceAuto")], ...Object.entries(languages)]
          .map(([value, title]) => ({
            title: title!,
            isChosen: settings.language === value,
            choose: () => set({ language: value! }),
          }))), "", "globe"),
        row(t("appearance"), appearancePicker(), "", "contrast"),
        row(t("appIcon"), appIconPicker(), "", "app"),
      ),
      group(t("sheetsGroup"),
        row(t("launch"), pick(t("launch"), "launch", { last: t("launchLast"), new: t("launchNew") }), "", "launch"),
        row(t("newSheetStart"), pick(t("newSheetStart"), "newSheetStart",
          { line: t("startLine"), heading: t("startHeading") }), t("newSheetStartCap"), "alignLeft"),
        row(t("sort"), pick(t("sort"), "sort",
          { edited: t("sortEdited"), created: t("sortCreated"), name: t("sortName") }), "", "sort"),
        row(commandN, pick(commandN, "commandN", {
          sheet: t("commandNNewSheet"), window: t("commandNNewWindow"),
        }), t("commandNCap"), isMac ? "command" : "keyboard"),
      ),
      quickSection(),
      taxSection(),
      // The macOS app only leaves its sheets on a Mac.
      migrate && isMac ? group(t("importMacTitle"),
        row(t("importMac"), el("button", {
          class: "button",
          onclick: () => {
            void migrate().then((count) => showMessage(
              t("importMacTitle"),
              count > 0 ? t("importMacDone").replace("{n}", String(count)) : t("importMacNone"),
            )).catch(() => showMessage(t("importMacTitle"), t("importMacNone")));
          },
        }, t("importMacAction")), t("importMacCap"), "importFile")) : false,
    ],

    notebook: () => [
      group("",
        toggle(t("lineNumbers"), "lineNumbers", "", "listNumber"),
        toggle(t("hideSidebarButton"), "hideSidebarButton",
          t("hideSidebarButtonCap").replace("{key}", shortcut("\\")), "sidebar"),
      ),
      group(t("floatingTotal"),
        toggle(t("showTotalBar"), "showTotal", "", "sum"),
        settings.showTotal && row(t("total"), pick(t("total"), "statistic", statisticNames()), "", "chart"),
        settings.showTotal && toggle(t("reserveTotal"), "reserveTotal", t("reserveTotalCap"), "totalBottom"),
        settings.showTotal && toggle(t("totalLinked"), "totalLinked", t("totalLinkedCap"), "link"),
        settings.showTotal && toggle(t("totalVariables"), "totalVariables", t("totalVariablesCap"), "abc"),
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
      el("div", { class: "styling-preview-sticky" }, previewSheet()),
      colorPresetsSection(),
      group(t("colors"),
        el("div", { class: "surface-row" },
          el("span", { class: "color-cell-name" }, t("surface")),
          surfaceSwatches(),
        ),
        el("div", { class: "color-grid" }, ...roles.map(colorCell)),
        Object.keys(settings.colors).length > 0 && el("div", { class: "color-actions" },
          el("button", { class: "button", onclick: () => set({ colors: {} }) }, icon("reset"), t("resetColors"))),
      ),
      group(t("answerColumn"),
        row(t("width"), stepper(t("width"), "answersWidth", 10)),
        row(t("alignment"), segments(t("alignment"), "alignment", { left: t("left"), right: t("right") })),
      ),
      group(t("typography"),
        row(t("font"), fontPicker()),
        facePicker(),
        row(t("fontSize"), stepper(t("fontSize"), "fontSize")),
      ),
    ],

    constants: () => [
      table("constants", t("constants"), t("constantsIntro"), [t("value"), "12 * rent"], t("addConstant"),
        t("deleteConstant"), (preview) => preview.constants),
      table("units", t("units"), t("unitsIntro"), [t("definition"), "12 feet"], t("addUnit"),
        t("deleteUnit"), (preview) => preview.units),
    ],

    obsidian: () => [obsidianSection()],
    about: () => [
      el("section", { class: "about-hero" },
        el("img", {
          class: "about-icon",
          src: settings.appIcon === "light" ? lightIcon : darkIcon,
          alt: "",
        }),
        el("h3", { class: "about-name" }, "Numlex Desktop"),
        el("p", { class: "version" }, t("version").replace("{n}", version)),
        el("div", { class: "about-links" },
          el("button", {
            class: "button",
            onclick: () => void backend.openUrl("https://numlex.tech/docs/"),
          }, icon("book"), t("documentation")),
          el("button", {
            class: "button",
            onclick: () => void backend.openUrl("https://github.com/Qulierm/Numlex"),
          }, icon("code"), "GitHub"),
        ),
      ),
      updatesSection(),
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
      CommandOrControl: "Ctrl", Command: "Win", Super: "Win", Control: "Ctrl", Alt: "Alt", Shift: "Shift",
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

  function appearancePicker() {
    const choices: [Settings["appearance"], string][] = [
      ["auto", t("appearanceAuto")],
      ["light", t("appearanceLight")],
      ["dark", t("appearanceDark")],
      ["black", t("appearanceBlack")],
    ];
    const swatch = (mode: "light" | "dark" | "black", extra = "") =>
      el("span", { class: `theme-swatch ${mode}${extra}`, "aria-hidden": "true" },
        el("span", { class: "swatch-lines" },
          el("i", { class: "w1" }),
          el("i", { class: "w2" }),
          el("i", { class: "w3" }),
        ),
        el("span", { class: "swatch-panel" },
          el("i", { class: "a1" }),
          el("i", { class: "a2" }),
        ),
      );
    return el("div", { class: "theme-picker", role: "radiogroup", "aria-label": t("appearance") },
      ...choices.map(([value, title]) => {
        const chosen = settings.appearance === value;
        const radio = el("input", {
          type: "radio",
          name: "appearance",
          value,
          onchange: () => set({ appearance: value }),
        });
        radio.checked = chosen;
        const preview = value === "auto"
          ? el("span", { class: "theme-swatch-split", "aria-hidden": "true" },
            swatch("light", " half-left"),
            swatch("dark", " half-right"),
          )
          : swatch(value);
        return el("label", { class: chosen ? "theme-option chosen" : "theme-option" },
          radio,
          el("span", { class: "theme-card" },
            preview,
            chosen && el("span", { class: "pick-badge", "aria-hidden": "true" }, icon("checkCircle")),
          ),
          el("span", { class: "theme-label" }, title),
        );
      }));
  }

  function appIconPicker() {
    const choices: [Settings["appIcon"], string, string][] = [
      ["dark", t("appIconDark"), darkIcon],
      ["light", t("appIconLight"), lightIcon],
    ];
    const squircle = el("span", { class: "icon-ring", "aria-hidden": "true" });
    squircle.innerHTML = '<svg viewBox="0 0 60 60"><path d="M58.80,30.00L58.77,38.34L58.69,41.41L58.55,43.70L58.35,45.58L58.09,47.19L57.78,48.61L57.41,49.88L56.98,51.02L56.48,52.05L55.92,52.98L55.30,53.83L54.60,54.60L53.83,55.30L52.98,55.92L52.05,56.48L51.02,56.98L49.88,57.41L48.61,57.78L47.19,58.09L45.58,58.35L43.70,58.55L41.41,58.69L38.34,58.77L30.00,58.80L21.66,58.77L18.59,58.69L16.30,58.55L14.42,58.35L12.81,58.09L11.39,57.78L10.12,57.41L8.98,56.98L7.95,56.48L7.02,55.92L6.17,55.30L5.40,54.60L4.70,53.83L4.08,52.98L3.52,52.05L3.02,51.02L2.59,49.88L2.22,48.61L1.91,47.19L1.65,45.58L1.45,43.70L1.31,41.41L1.23,38.34L1.20,30.00L1.23,21.66L1.31,18.59L1.45,16.30L1.65,14.42L1.91,12.81L2.22,11.39L2.59,10.12L3.02,8.98L3.52,7.95L4.08,7.02L4.70,6.17L5.40,5.40L6.17,4.70L7.02,4.08L7.95,3.52L8.98,3.02L10.12,2.59L11.39,2.22L12.81,1.91L14.42,1.65L16.30,1.45L18.59,1.31L21.66,1.23L30.00,1.20L38.34,1.23L41.41,1.31L43.70,1.45L45.58,1.65L47.19,1.91L48.61,2.22L49.88,2.59L51.02,3.02L52.05,3.52L52.98,4.08L53.83,4.70L54.60,5.40L55.30,6.17L55.92,7.02L56.48,7.95L56.98,8.98L57.41,10.12L57.78,11.39L58.09,12.81L58.35,14.42L58.55,16.30L58.69,18.59L58.77,21.66Z"/></svg>';
    return el("div", { class: "icon-picker", role: "radiogroup", "aria-label": t("appIcon") },
      ...choices.map(([value, title, src]) => {
        const chosen = settings.appIcon === value;
        const radio = el("input", {
          type: "radio",
          name: "appIcon",
          value,
          onchange: () => set({ appIcon: value }),
        });
        radio.checked = chosen;
        return el("label", { class: chosen ? "icon-option chosen" : "icon-option" },
          radio,
          el("span", { class: "icon-card" },
            el("img", { src, alt: "" }),
            squircle.cloneNode(true),
            chosen && el("span", { class: "pick-badge", "aria-hidden": "true" }, icon("checkCircle")),
          ),
          el("span", { class: "icon-label" }, title),
        );
      }));
  }

  /** Only when the section opens: reading the vaults can make macOS ask the user. */
  async function loadVaults() {
    if (section !== "obsidian") return;
    try {
      vaults = await backend.obsidianVaults();
    } catch (error) {
      console.error("No vaults:", error);
      vaults = [];
    }
    if (section === "obsidian" && dialog.open) redraw();
  }

  function obsidianSection() {
    const install = (vault: Vault) => {
      const title = t(vault.state === "missing" ? "obsidianInstall" : "obsidianUpdate");
      const button = el("button", {
        class: "button",
        "aria-label": `${title}: ${vault.name}`,
        onclick: () => {
          button.disabled = true;
          void backend.installObsidianPlugin(vault.id)
            .catch((error) => {
              console.error("Plugin not installed:", error);
              showMessage(t("obsidianFailed"), String(error));
            })
            .finally(loadVaults);
        },
      }, title);
      return button;
    };
    const vaultRow = (vault: Vault) => row(
      vault.name,
      vault.state === "current" ? el("output", {}, t("obsidianInstalled")) : install(vault),
      vault.state === "missing" || vault.enabled ? vault.path : t("obsidianTurnOn"),
      "folder",
    );
    const note = (key: Key) => el("p", { class: "note" }, t(key));
    return el("section", { class: "vaults" },
      note("obsidianCap"),
      vaults === null && note("obsidianUnavailable"),
      vaults?.length === 0 && note("obsidianNoVaults"),
      ...(vaults ?? []).map(vaultRow),
      !!vaults?.length && note("obsidianRestart"),
    );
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
      toggle(t("updatesAuto"), "updatesAuto", t("updatesAutoCap"), "history"),
      row(t("updatesCheckNow"), button, "", "refresh"),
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
      toggle(quickIcon, "quickMenuBarIcon", t("quickMenuBarIconCap"), "menubar"),
      toggle(t("quickKeepInput"), "quickKeepInput", t("quickKeepInputCap"), "history"),
      row(t("quickPlacement"), pick(t("quickPlacement"), "quickPlacement", {
        remembered: t("quickPlacementRemembered"), centered: t("quickPlacementCentered"),
      }), t("quickPlacementCap"), "placement"),
      row(t("quickShortcut"), button, recordingQuick ? recordHint : t("quickShortcutCap"), "keyboard"),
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
      row(t("taxPreset"), taxPreset(), t("taxPresetCap"), "globe"),
      row(t("taxName"), field(t("taxName"), settings.taxName, 40, (value) => change({ taxName: value })), t("taxNameCap"), "tag"),
      row(t("taxRate"), el("div", { class: "tax-rate" },
        field(t("taxRate"), settings.taxRate, 12, (value) => change({ taxRate: value }), "field short"), "%"),
        t("taxRateCap"), "percent"),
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
        const text = zoneText[state] ?? "";
        const isProblem = Boolean(state) && state !== "active" && state !== "empty";
        status.classList.toggle("problem", isProblem);
        if (state === "active") status.replaceChildren(statusIcon("checkCircle", "ok"), text);
        else if (isProblem) status.replaceChildren(statusIcon("warning", "bad"), text);
        else status.textContent = text;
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
        }, icon("trash")),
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
          ? el("div", { class: "empty-card" },
            icon("globe"),
            el("strong", {}, t("timezonesEmptyTitle")),
            el("p", {}, t("timezonesEmptyCap")),
            el("button", {
              class: "button primary",
              onclick: addZone,
            }, icon("plus"), t("timezonesAdd")),
          )
          : el("div", { class: "zone-list-wrap" },
            el("div", { class: "zone-list" }, ...zoneRows),
            el("button", {
              class: "button",
              disabled: settings.customTimeZones.length >= 100,
              onclick: addZone,
            }, icon("plus"), t("timezonesAdd")),
          ),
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
      ...line("", part("heading-marker", "# "), part("heading", "Numlex"), "  ", part("comment", "// 2026")),
      ...line("$950", part("variable", "rent"), " ", part("operator", "="), " ", part("money", "$950")),
      ...line("240", part("label", "Hotel:"), " ", part("number", "3"), " ", part("operator", "×"), " ", part("number", "80")),
      ...line("120 min", part("number", "2"), " ", part("unit", "h"), " ", part("specifier", "in"), " ", part("unit", "min")),
    );
  }

  function surfaceSwatches() {
    const names: Record<Settings["surface"], string> = {
      neutral: t("surfaceNeutral"),
      sand: t("surfaceSand"),
      slate: t("surfaceSlate"),
      sage: t("surfaceSage"),
      blush: t("surfaceBlush"),
    };
    return el("div", { class: "surface-swatches", role: "radiogroup", "aria-label": t("surface") },
      ...options("surface").map((value) => {
        const active = settings.surface === value;
        return el("button", {
          class: active ? "surface-chip active" : "surface-chip",
          role: "radio",
          "aria-checked": String(active),
          title: names[value],
          onclick: () => set({ surface: value }),
        },
          el("i", { style: `background: var(--surface-${value})` }),
          el("span", {}, names[value]),
        );
      }));
  }

  function sameColors(a: Partial<Record<Role, string>>, b: Partial<Record<Role, string>>): boolean {
    return roles.every((role) => (a[role] ?? defaultColors[role]) === (b[role] ?? defaultColors[role]));
  }

  function colorPresetsSection() {
    const isDefault = settings.surface === "neutral" && sameColors(settings.colors, {});
    const swatches = (surface: Settings["surface"], colors: Partial<Record<Role, string>>) =>
      el("span", { class: "preset-dots", "aria-hidden": "true" },
        el("i", { style: `background: var(--surface-${surface})` }),
        el("i", { style: `background: ${colorOf(colors.numbers ?? defaultColors.numbers)}` }),
        el("i", { style: `background: ${colorOf(colors.variables ?? defaultColors.variables)}` }),
        el("i", { style: `background: ${colorOf(colors.units ?? defaultColors.units)}` }),
      );
    const applyPreset = (surface: Settings["surface"], colors: Partial<Record<Role, string>>) =>
      set({ surface, colors: { ...colors } });
    const removePreset = (id: string) =>
      set({ colorPresets: settings.colorPresets.filter((preset) => preset.id !== id) });
    const presetChip = (preset: ColorPreset) => {
      const active = settings.surface === preset.surface && sameColors(settings.colors, preset.colors);
      return el("div", { class: active ? "preset-chip active" : "preset-chip" },
        el("button", {
          class: "preset-apply",
          "aria-pressed": String(active),
          onclick: () => applyPreset(preset.surface, preset.colors),
        }, swatches(preset.surface, preset.colors), el("span", {}, preset.name)),
        el("button", {
          class: "preset-remove",
          "aria-label": `${t("deletePreset")}: ${preset.name}`,
          title: t("deletePreset"),
          onclick: () => removePreset(preset.id),
        }, icon("close")),
      );
    };
    const nameField = el("input", {
      class: "field",
      type: "text",
      maxlength: 40,
      placeholder: t("presetNamePlaceholder"),
      "aria-label": t("presetNamePlaceholder"),
    });
    const saveButton = el("button", {
      class: "button",
      disabled: true,
      onclick: () => {
        const name = nameField.value.trim();
        if (!name) return;
        const existing = settings.colorPresets.find((preset) => preset.name.toLowerCase() === name.toLowerCase());
        const next: ColorPreset = {
          id: existing?.id ?? crypto.randomUUID(),
          name,
          surface: settings.surface,
          colors: { ...settings.colors },
        };
        const colorPresets = existing
          ? settings.colorPresets.map((preset) => (preset.id === existing.id ? next : preset))
          : [...settings.colorPresets, next].slice(0, 30);
        set({ colorPresets });
      },
    }, icon("plus"), t("savePreset"));
    nameField.addEventListener("input", () => {
      saveButton.disabled = nameField.value.trim() === "";
    });
    nameField.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Enter" && !saveButton.disabled) saveButton.click();
    });

    return group(t("colorPresets"),
      el("div", { class: "preset-list" },
        el("div", { class: isDefault ? "preset-chip active" : "preset-chip" },
          el("button", {
            class: "preset-apply",
            "aria-pressed": String(isDefault),
            onclick: () => applyPreset("neutral", {}),
          }, swatches("neutral", {}), el("span", {}, t("defaultPreset"))),
        ),
        ...settings.colorPresets.map(presetChip),
      ),
      settings.colorPresets.length < 30 && el("div", { class: "preset-save" }, nameField, saveButton),
    );
  }

  function colorCell(role: Role) {
    const title = t(`role${role[0]!.toUpperCase()}${role.slice(1)}` as Key);
    const chosen = settings.colors[role] ?? defaultColors[role];
    const isCustom = chosen.startsWith("#");
    const put = (color: string) => {
      const { [role]: _, ...others } = settings.colors;
      return { colors: color === defaultColors[role] ? others : { ...others, [role]: color } };
    };
    const dotsEl = el("div", { class: "swatch-row", role: "group", "aria-label": title });
    const dotButtons = presets.map((preset) => {
      const label = t(`color${preset[0]!.toUpperCase()}${preset.slice(1)}` as Key);
      const active = chosen === preset;
      const btn = el("button", {
        class: active ? "swatch-dot active" : "swatch-dot",
        "aria-label": `${title}: ${label}`,
        "aria-pressed": String(active),
        title: label,
        style: `--dot: ${colorOf(preset)}`,
        onclick: () => set(put(preset)),
      });
      return btn;
    });
    const custom = el("input", {
      type: "color",
      class: "swatch-custom-input",
      "aria-label": `${title}: ${t("customColor")}`,
      // Drawing again would close the system's color picker.
      oninput: () => {
        change(put(custom.value));
        customBtn.classList.add("active");
        customBtn.style.setProperty("--dot", custom.value);
        customBtn.title = custom.value;
        customBtn.querySelector(".icon")?.remove();
        for (const btn of dotButtons) {
          btn.classList.remove("active");
          btn.setAttribute("aria-pressed", "false");
        }
      },
      onchange: () => set(put(custom.value)),
    });
    custom.value = isCustom ? chosen : "#888888";
    const customBtn = el("label", {
      class: isCustom ? "swatch-dot swatch-custom active" : "swatch-dot swatch-custom",
      title: isCustom ? chosen : t("custom"),
      style: isCustom ? `--dot: ${chosen}` : undefined,
    }, custom, !isCustom && icon("plus"));
    dotsEl.append(...dotButtons, customBtn);
    return el("div", { class: "color-cell" },
      el("span", { class: "color-cell-name" }, title),
      dotsEl,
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
        output.classList.toggle("problem", problem !== "");
        if (problem) output.replaceChildren(statusIcon("warning", "bad"), problem);
        else if (result.status === "active" && result.text) output.replaceChildren(statusIcon("checkCircle", "ok"), `= ${result.text}`);
        else if (result.status === "active") output.replaceChildren(statusIcon("checkCircle", "ok"));
        else output.textContent = result.text ? `= ${result.text}` : "";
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
        }, icon("trash")),
        output);
    });
    const addRow = () => {
      set({ [key]: [...settings[key], { name: "", value: "" }] });
      [...page.querySelectorAll<HTMLInputElement>(`[data-table=${key}] .entry`)].at(-1)?.querySelector("input")?.focus();
    };
    const isConstants = key === "constants";
    return el("section", { class: "table", "data-table": key },
      el("h3", { class: "section-heading" }, icon(isConstants ? "fn" : "ruler"), title),
      el("p", {}, intro),
      rows.length === 0
        ? el("div", { class: "empty-card" },
          icon(isConstants ? "fn" : "ruler"),
          el("strong", {}, t(isConstants ? "constantsEmptyTitle" : "unitsEmptyTitle")),
          el("p", {}, t(isConstants ? "constantsEmptyCap" : "unitsEmptyCap")),
          el("button", { class: "button primary", onclick: addRow }, icon("plus"), add),
        )
        : el("div", { class: "zone-list-wrap" },
          ...list,
          rows.length < MAX_ROWS && el("button", { class: "button", onclick: addRow }, icon("plus"), add),
        ),
    );
  }

  // Drawn again after a change, so the dialog speaks a new language at once.
  function draw() {
    showPreview = [];
    zoneStatusSetters = [];
    dialog.setAttribute("aria-label", t("settings"));
    nav.replaceChildren(
      el("h2", {}, t("settings")),
      ...sections.filter(([id]) => id !== "obsidian" || backend.inApp).map(([id, title, symbol]) =>
        el("button", {
          "aria-current": id === section ? "page" : undefined,
          onclick: (event: MouseEvent) => {
            section = id;
            draw();
            page.scrollTop = 0;
            fadeIn(page);
            void loadVaults();
            if (event.detail === 0) nav.querySelector<HTMLElement>("[aria-current]")?.focus();
          },
        }, icon(symbol), el("span", {}, t(title)))),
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
  void loadVaults();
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

function statusIcon(name: IconName, state: "ok" | "bad"): HTMLElement {
  const holder = icon(name);
  holder.classList.add("status-icon", state);
  return holder;
}

function problemText(key: "constants" | "units", status: string): string {
  if (status === "active" || status === "empty") return "";
  const prefix = key === "constants" ? "constant" : "unit";
  return t(`${prefix}${status[0]!.toUpperCase()}${status.slice(1)}` as Key);
}
