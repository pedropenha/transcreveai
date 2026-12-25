/**
 * Meeting rules by app (FR-008-15): one row per app out of the detector's
 * table, which has a line per program file. No React, no IPC: unit-tested in
 * meetingRules.test.ts.
 */

import type { MeetingAppRule } from "@/bindings";

export const RULE_ACTIONS = ["ask", "auto_start", "ignore"] as const;
export type RuleAction = (typeof RULE_ACTIONS)[number];

export interface RuleRow {
  key: string;
  label: string;
  /** Rules of the detector behind this row; an action applies to them all. */
  ids: string[];
  /** Null when the programs of the same app have different actions. */
  action: RuleAction | null;
  /** Only what the user added can be removed. */
  isRemovable: boolean;
  /** Program file, shown for what the user added. */
  program: string | null;
  /** Text the window title must have, when the rule asks for one. */
  windowTitle: string | null;
}

const isAction = (value: string): value is RuleAction =>
  (RULE_ACTIONS as readonly string[]).includes(value);

/** The detector asks when it does not know the action; so does the screen. */
const actionOf = (rule: MeetingAppRule): RuleAction =>
  isAction(rule.action) ? rule.action : "ask";

const IGNORE_CASE = "(?i)";
const SPECIAL = /[\\^$.*+?()[\]{}|]/g;

/** The detector matches titles with a regex; the user types plain text. */
export function titlePattern(text: string): string | null {
  const title = text.trim();
  if (title === "") return null;
  return IGNORE_CASE + title.replace(SPECIAL, "\\$&");
}

/** What the user typed, back from `titlePattern`. */
export function titleText(pattern: string | null): string | null {
  if (pattern === null) return null;
  return pattern.startsWith(IGNORE_CASE)
    ? pattern.slice(IGNORE_CASE.length).replace(/\\(.)/g, "$1")
    : pattern;
}

/** Programs whose file is not called what people call the program. */
const KNOWN_FILES: Partial<Record<string, ReadonlyMap<string, string>>> = {
  windows: new Map([
    ["google chrome", "chrome.exe"],
    ["edge", "msedge.exe"],
    ["microsoft edge", "msedge.exe"],
    ["mozilla firefox", "firefox.exe"],
    ["brave browser", "brave.exe"],
    ["teams", "ms-teams.exe"],
    ["microsoft teams", "ms-teams.exe"],
    ["webex", "CiscoCollabHost.exe"],
  ]),
  macos: new Map([
    ["chrome", "Google Chrome.app"],
    ["edge", "Microsoft Edge.app"],
    ["brave", "Brave Browser.app"],
    ["teams", "Microsoft Teams.app"],
    ["zoom", "zoom.us.app"],
  ]),
};

/** Program file as the detector sees it: "Discord" → "Discord.exe". */
export function programFile(typed: string, osType: string): string {
  const name = typed.trim().split(/[\\/]/).pop() ?? "";
  if (name === "" || /\.(exe|app)$/i.test(name)) return name;
  const known = KNOWN_FILES[osType]?.get(name.toLowerCase());
  if (known !== undefined) return known;
  if (osType === "windows") return `${name}.exe`;
  return osType === "macos" ? `${name}.app` : name;
}

/** The rule that already answers for this program and window title. */
export function sameRule(
  rules: readonly MeetingAppRule[],
  program: string,
  windowTitle: string,
): MeetingAppRule | undefined {
  const keyOf = (file: string, title: string | null) =>
    `${file}\n${title ?? ""}`.toLowerCase();
  const wanted = keyOf(program, windowTitle.trim());
  return rules.find(
    (rule) => keyOf(rule.exe, titleText(rule.title_pattern)) === wanted,
  );
}

function builtinRow(label: string, rules: readonly MeetingAppRule[]): RuleRow {
  const actions = new Set(rules.map(actionOf));
  const [first] = actions;
  return {
    key: `builtin-${label}`,
    label,
    ids: rules.map((rule) => rule.id),
    action: actions.size === 1 && first !== undefined ? first : null,
    isRemovable: false,
    program: null,
    windowTitle: null,
  };
}

/** The app's own rules first, in the order given, then the user's. */
export function ruleRows(rules: readonly MeetingAppRule[]): RuleRow[] {
  const builtin = rules.filter((rule) => rule.builtin);
  const labels = [...new Set(builtin.map((rule) => rule.label))];
  return [
    ...labels.map((label) =>
      builtinRow(
        label,
        builtin.filter((rule) => rule.label === label),
      ),
    ),
    ...rules
      .filter((rule) => !rule.builtin)
      .map((rule) => ({
        key: rule.id,
        label: rule.label,
        ids: [rule.id],
        action: actionOf(rule),
        isRemovable: true,
        program: rule.exe,
        windowTitle: titleText(rule.title_pattern),
      })),
  ];
}
