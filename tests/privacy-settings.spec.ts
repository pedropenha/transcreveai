import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import {
  DEFAULT_APP_SETTINGS,
  installTauriMock,
  type CommandHandlers,
} from "./helpers/tauri-mock";

/** Configurações › App › Privacidade (F011). */

const PROVIDERS = [
  {
    id: "openai",
    label: "OpenAI",
    base_url: "https://api.openai.com/v1",
    allow_base_url_edit: false,
    models_endpoint: "/models",
    supports_structured_output: true,
  },
];

async function openPrivacy(page: Page, handlers: CommandHandlers = {}) {
  let settings: Record<string, unknown> = {
    ...DEFAULT_APP_SETTINGS,
    offline_mode: false,
    post_process_enabled: false,
    post_process_provider_id: "openai",
    post_process_providers: PROVIDERS,
  };
  const mock = await installTauriMock(page, {
    get_app_settings: () => settings,
    change_offline_mode_setting: ({ enabled }) => {
      settings = { ...settings, offline_mode: enabled };
      return null;
    },
    llm_summary_status: () => ({
      enabled: !settings.offline_mode,
      provider_id: "openai",
      provider_label: "OpenAI",
      model: "gpt",
      key_hint: null,
      missing_api_key: false,
      missing_model: false,
      offline: settings.offline_mode,
      fallback_provider_ids: [],
    }),
    assistant_get_state: { providerId: null, providerReady: false },
    connector_list_connections: [],
    ...handlers,
  });
  await page.goto("/");
  await page.getByTitle("Settings").click();
  await page
    .getByRole("navigation", { name: "Settings sections" })
    .getByRole("button", { name: "Privacy", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { level: 1, name: "Privacy" }),
  ).toBeVisible();
  return mock;
}

const summaryRow = (page: Page) =>
  page
    .locator("dl > div")
    .filter({ hasText: "Meeting transcript and notes, for the summary" });

async function openEraseDialog(page: Page) {
  await page.getByRole("button", { name: "Erase everything" }).click();
  return page.getByRole("dialog", { name: "Erase all data" });
}

test.describe("privacy settings", () => {
  test("offline mode changes what is sent", async ({ page }) => {
    await openPrivacy(page);
    await expect(summaryRow(page)).toContainText("Sent to OpenAI");
    await page
      .getByRole("checkbox", { name: "Offline mode" })
      .click({ force: true });
    await expect(summaryRow(page)).toContainText("Blocked by offline mode");
  });

  test("names who takes over when the sign-in expires", async ({ page }) => {
    await openPrivacy(page, {
      llm_summary_status: {
        enabled: true,
        provider_id: "cli_agent/claude_code",
        fallback_provider_ids: ["openai"],
      },
      get_app_settings: {
        ...DEFAULT_APP_SETTINGS,
        post_process_provider_id: "cli_agent/claude_code",
        post_process_providers: [
          {
            ...PROVIDERS[0],
            id: "cli_agent/claude_code",
            label: "Claude Code",
            base_url: "cli-agent://claude",
          },
          ...PROVIDERS,
        ],
      },
      connector_list_connections: [
        { id: "1", label: "Azure", enabled: true, status: "ready" },
        { id: "2", label: "Old", enabled: true, status: "disconnected" },
      ],
    });
    await expect(summaryRow(page)).toContainText(
      "Sent to Claude Code. If the sign-in expires, to OpenAI",
    );
    await expect(
      page.locator("dl > div").filter({ hasText: "connected services" }),
    ).toContainText("Sent to Azure");
  });

  test("what could not be read is not shown as safe", async ({ page }) => {
    await openPrivacy(page, {
      llm_summary_status: () => Promise.reject(new Error("unavailable")),
    });
    await expect(summaryRow(page)).toContainText("Could not be checked");
  });

  test("erases only after the word is typed", async ({ page }) => {
    const mock = await openPrivacy(page);
    await page.evaluate(() => localStorage.setItem("kept", "1"));
    const dialog = await openEraseDialog(page);
    const confirm = dialog.getByRole("button", { name: "Erase and restart" });
    await expect(confirm).toBeDisabled();
    await dialog.getByRole("textbox").fill("era");
    await expect(confirm).toBeDisabled();
    await dialog.getByRole("textbox").fill("erase");
    await confirm.click();

    await expect
      .poll(() => page.evaluate(() => localStorage.getItem("kept")))
      .toBeNull();
    expect(
      mock.calls.find((call) => call.cmd === "data_erase_request")?.args,
    ).toEqual({ includeModels: false });
    // The core closes the app: until then there is nothing left to cancel.
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
  });

  test("a refused erasure explains why and clears nothing", async ({
    page,
  }) => {
    const mock = await openPrivacy(page, {
      data_erase_request: () =>
        Promise.reject({ code: "busy", message: "recording" }),
    });
    await page.evaluate(() => localStorage.setItem("kept", "1"));
    const dialog = await openEraseDialog(page);
    await dialog.getByRole("checkbox").check();
    await dialog.getByRole("textbox").fill("ERASE");
    await dialog.getByRole("button", { name: "Erase and restart" }).click();
    await expect(dialog.getByRole("alert")).toContainText(
      "Finish the dictation or meeting in progress",
    );
    expect(
      mock.calls.find((call) => call.cmd === "data_erase_request")?.args,
    ).toEqual({ includeModels: true });
    expect(await page.evaluate(() => localStorage.getItem("kept"))).toBe("1");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
  });

  for (const [outcome, notice] of [
    ["done", "All the data was erased."],
    ["incomplete", "some files were in use"],
    ["keys_left", "password vault did not answer"],
  ] as const) {
    test(`the next start tells how the erasure ended (${outcome})`, async ({
      page,
    }) => {
      await installTauriMock(page, {
        // Everything was erased: it starts from the first setup screen.
        get_app_settings: { app_language: "en", debug_mode: false },
        data_erase_take_outcome: outcome,
      });
      await page.goto("/");
      await expect(page.getByText(notice).first()).toBeVisible();
    });
  }

  for (const colorScheme of ["light", "dark"] as const) {
    test(`has no accessibility violations (${colorScheme})`, async ({
      page,
    }) => {
      await page.emulateMedia({ colorScheme });
      await openPrivacy(page);
      const panel = await new AxeBuilder({ page })
        .include(".st-main")
        .analyze();
      expect(panel.violations.map((violation) => violation.id)).toEqual([]);

      const dialog = await openEraseDialog(page);
      await dialog.getByRole("textbox").fill("erase");
      const scan = await new AxeBuilder({ page })
        .include('[role="dialog"]')
        .analyze();
      expect(scan.violations.map((violation) => violation.id)).toEqual([]);
    });
  }
});
