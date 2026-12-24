import assert from "node:assert/strict";
import type { MeetingAppRule } from "@/bindings";
import {
  programFile,
  ruleRows,
  sameRule,
  titlePattern,
  titleText,
} from "./meetingRules";

const rule = (
  id: string,
  label: string,
  over: Partial<MeetingAppRule> = {},
): MeetingAppRule => ({
  id,
  exe: `${id}.exe`,
  title_pattern: null,
  label,
  action: "ask",
  builtin: true,
  ...over,
});

// The programs of one app become a single row, and the user's rules follow.
{
  const rows = ruleRows([
    rule("zoom", "Zoom"),
    rule("meet-chrome", "Google Meet", { action: "ignore" }),
    rule("discord", "Discord", { builtin: false, action: "auto_start" }),
    rule("meet-edge", "Google Meet", { action: "ignore" }),
  ]);
  assert.deepEqual(
    rows.map((row) => [row.label, row.ids, row.action, row.isRemovable]),
    [
      ["Zoom", ["zoom"], "ask", false],
      ["Google Meet", ["meet-chrome", "meet-edge"], "ignore", false],
      ["Discord", ["discord"], "auto_start", true],
    ],
  );
  assert.equal(rows[0]?.program, null);
  assert.equal(rows[2]?.program, "discord.exe");
}

// Different actions under one app have no single answer to show.
{
  const [teams] = ruleRows([
    rule("teams", "Teams"),
    rule("teams-new", "Teams", { action: "ignore" }),
  ]);
  assert.equal(teams?.action, null);
}

// Two rules the user gave the same name are still two rules; an action this
// version does not know reads as "ask", like in the detector.
{
  const rows = ruleRows([
    rule("a", "Calls", { builtin: false, action: "later" }),
    rule("b", "Calls", { builtin: false }),
  ]);
  assert.equal(rows.length, 2);
  assert.equal(rows[0]?.action, "ask");
}

// People write the name of the program, not of its file.
assert.equal(programFile("Google Chrome", "windows"), "chrome.exe");
assert.equal(programFile("teams", "windows"), "ms-teams.exe");
assert.equal(programFile("Zoom", "macos"), "zoom.us.app");
assert.equal(programFile("Zoom", "windows"), "Zoom.exe");
assert.equal(programFile("constructor", "windows"), "constructor.exe");

// One program and title have one rule; another title is another rule.
{
  const rules = [
    rule("zoom", "Zoom", { exe: "Zoom.exe" }),
    rule("meet", "Meet", {
      exe: "chrome.exe",
      title_pattern: titlePattern("Meet"),
    }),
  ];
  assert.equal(sameRule(rules, "zoom.exe", "")?.id, "zoom");
  assert.equal(sameRule(rules, "chrome.exe", " meet ")?.id, "meet");
  assert.equal(sameRule(rules, "chrome.exe", "Jitsi"), undefined);
  assert.equal(sameRule(rules, "Discord.exe", ""), undefined);
}

// Plain text goes to the detector escaped and comes back as typed.
{
  assert.equal(titlePattern("  "), null);
  assert.equal(titlePattern("Jitsi (sala 1.2)"), "(?i)Jitsi \\(sala 1\\.2\\)");
  for (const text of ["Jitsi (sala 1.2)", "C:\\x", "a|b?", "Reunião [1]"]) {
    assert.equal(titleText(titlePattern(text)), text);
  }
  assert.equal(titleText("^Meet\\s*[-:]"), "^Meet\\s*[-:]");
  assert.equal(titleText(null), null);
}

// The program can be typed by its name, or pasted with its folder.
assert.equal(programFile(" Discord ", "windows"), "Discord.exe");
assert.equal(programFile("C:\\Apps\\Discord.EXE", "windows"), "Discord.EXE");
assert.equal(programFile("Discord", "macos"), "Discord.app");
assert.equal(programFile("discord", "linux"), "discord");
assert.equal(programFile("  ", "windows"), "");

console.log("meetingRules tests passed");
