import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import {
  DEFAULT_APP_SETTINGS,
  installTauriMock,
  type CommandHandlers,
} from "./helpers/tauri-mock";

/** Configurações › Uso › Reuniões (FR-008-15, FR-010-27). */

interface Rule {
  id: string;
  exe: string;
  title_pattern: string | null;
  label: string;
  action: string;
  builtin: boolean;
}

const builtin = (id: string, label: string, action = "ask"): Rule => ({
  id,
  exe: `${id}.exe`,
  title_pattern: null,
  label,
  action,
  builtin: true,
});

async function openMeetings(page: Page, handlers: CommandHandlers = {}) {
  let settings: Record<string, unknown> = {
    ...DEFAULT_APP_SETTINGS,
    meeting_detection_enabled: true,
    meeting_max_minutes: 120,
  };
  let rules: Rule[] = [
    builtin("zoom", "Zoom"),
    builtin("meet-chrome", "Google Meet"),
    builtin("meet-edge", "Google Meet"),
  ];
  const mock = await installTauriMock(
    page,
    {
      get_app_settings: () => settings,
      meeting_settings_update: ({ patch }) => {
        settings = { ...settings, ...(patch as Record<string, unknown>) };
        return null;
      },
      meeting_rules_list: () => rules,
      meeting_rule_set_action: ({ id, action }) => {
        rules = rules.map((rule) =>
          rule.id === id ? { ...rule, action: String(action) } : rule,
        );
        return null;
      },
      meeting_rule_add: ({ exe, label, titlePattern, action }) => {
        const rule = {
          id: "user-1",
          exe: String(exe),
          label: String(label),
          title_pattern: titlePattern as string | null,
          action: String(action),
          builtin: false,
        };
        rules = [...rules, rule];
        return rule;
      },
      meeting_rule_delete: ({ id }) => {
        rules = rules.filter((rule) => rule.id !== id);
        return null;
      },
      ...handlers,
    },
    { osInternals: { os_type: "windows" } },
  );
  await page.goto("/");
  await page.getByTitle("Settings").click();
  await page
    .getByRole("navigation", { name: "Settings sections" })
    .getByRole("button", { name: "Meetings", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { level: 1, name: "Meetings" }),
  ).toBeVisible();
  return { mock, rules: () => rules, settings: () => settings };
}

const toggle = (page: Page, name: string) =>
  page.getByRole("checkbox", { name, exact: true });

const ruleOf = (page: Page, app: string) =>
  page.getByRole("group", { name: app, exact: true });

test.describe("meeting settings", () => {
  test("changes how meetings are detected and recorded", async ({ page }) => {
    const { settings } = await openMeetings(page);

    await page.getByRole("button", { name: "Maximum length: 2 hours" }).click();
    await page.getByRole("button", { name: "4 hours" }).click();
    await expect.poll(() => settings().meeting_max_minutes).toBe(240);

    // "Ask" is not what happens anymore, and the page says so.
    const note = page.getByText("also record by themselves");
    await expect(note).toHaveCount(0);
    await toggle(page, "Record without asking").click({ force: true });
    await expect.poll(() => settings().meeting_auto_start).toBe(true);
    await expect(note).toBeVisible();

    // Without detection, what depends on it can't be changed. The position
    // also places the notices of a recording started by hand.
    await toggle(page, "Detect meetings").click({ force: true });
    await expect.poll(() => settings().meeting_detection_enabled).toBe(false);
    await expect(toggle(page, "Detect any call")).toBeDisabled();
    await expect(note).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: "Notice position: Above the Flow Bar" }),
    ).toBeEnabled();
  });

  test("a setting that was not saved goes back and says so", async ({
    page,
  }) => {
    await openMeetings(page, {
      meeting_settings_update: () =>
        Promise.reject({ code: "internal", message: "disk" }),
    });
    await toggle(page, "Detect any call").click({ force: true });
    await expect(page.locator("[data-sonner-toast]")).toBeVisible();
    await expect(toggle(page, "Detect any call")).not.toBeChecked();
  });

  test("the rules can be loaded again after a failure", async ({ page }) => {
    let isBroken = true;
    await openMeetings(page, {
      meeting_rules_list: () =>
        isBroken
          ? Promise.reject({ code: "internal", message: "database" })
          : [builtin("zoom", "Zoom")],
    });
    await expect(page.getByText("could not be loaded")).toBeVisible();
    isBroken = false;
    await page.getByRole("button", { name: "Try again" }).click();
    await expect(ruleOf(page, "Zoom")).toBeVisible();
  });

  test("shows the rule changed from the notice of a meeting", async ({
    page,
  }) => {
    let action = "ask";
    await openMeetings(page, {
      meeting_rules_list: () => [builtin("zoom", "Zoom", action)],
    });
    await expect(ruleOf(page, "Zoom")).toContainText("Ask");
    action = "ignore";
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(ruleOf(page, "Zoom")).toContainText("Never ask");
  });

  test("an app has one rule, whatever its number of programs", async ({
    page,
  }) => {
    const { rules } = await openMeetings(page);
    const meet = ruleOf(page, "Google Meet");
    await expect(meet).toHaveCount(1);
    const choice = "What to do with Google Meet";
    await meet.getByRole("button", { name: `${choice}: Ask` }).click();
    await meet.getByRole("button", { name: "Never ask" }).click();
    await expect
      .poll(() => rules().map((rule) => rule.action))
      .toEqual(["ask", "ignore", "ignore"]);
    await expect(
      meet.getByRole("button", { name: `${choice}: Never ask` }),
    ).toBeVisible();
    // The app's own rules can be silenced, not removed.
    await expect(
      meet.getByRole("button", { name: "Remove the rule for Google Meet" }),
    ).toHaveCount(0);
  });

  test("adds an app by its name and removes it", async ({ page }) => {
    const { mock } = await openMeetings(page);
    const form = page.getByRole("form", { name: "Add an app" });
    await expect(form.getByRole("button", { name: "Add" })).toBeDisabled();
    await form.getByLabel("Program").fill("Discord");
    await form.getByRole("button", { name: "Add" }).click();

    const discord = ruleOf(page, "Discord");
    await expect(discord).toContainText("Discord.exe");
    expect(
      mock.calls.find((call) => call.cmd === "meeting_rule_add")?.args,
    ).toEqual({
      exe: "Discord.exe",
      label: "Discord",
      titlePattern: null,
      action: "ask",
    });
    await expect(form.getByLabel("Program")).toHaveValue("");

    await discord
      .getByRole("button", { name: "Remove the rule for Discord" })
      .click();
    await expect(discord).toHaveCount(0);
  });

  test("an app that has a rule does not get a second one", async ({ page }) => {
    const { mock } = await openMeetings(page);
    const form = page.getByRole("form", { name: "Add an app" });
    await form.getByLabel("Program").fill("Zoom");
    await expect(form).toContainText("The app will look for Zoom.exe.");
    await form.getByRole("button", { name: "Add" }).click();
    await expect(
      page.getByText("There is already a rule for Zoom"),
    ).toBeVisible();
    expect(mock.calls.map((call) => call.cmd)).not.toContain(
      "meeting_rule_add",
    );
  });

  test("a refused browser rule says what is missing and keeps the form", async ({
    page,
  }) => {
    await openMeetings(page, {
      meeting_rule_add: () =>
        Promise.reject({ code: "invalid_input", message: "needs a title" }),
    });
    const form = page.getByRole("form", { name: "Add an app" });
    await form.getByLabel("Program").fill("chrome");
    await form.getByRole("button", { name: "Add" }).click();
    await expect(
      page.getByText("also fill in the title of the meeting window"),
    ).toBeVisible();
    await expect(form.getByLabel("Program")).toHaveValue("chrome");
  });

  for (const colorScheme of ["light", "dark"] as const) {
    test(`has no accessibility violations (${colorScheme})`, async ({
      page,
    }) => {
      await page.emulateMedia({ colorScheme });
      await openMeetings(page);
      await expect(ruleOf(page, "Zoom")).toBeVisible();
      const scan = await new AxeBuilder({ page }).include(".st-main").analyze();
      expect(scan.violations.map((violation) => violation.id)).toEqual([]);
    });
  }
});
