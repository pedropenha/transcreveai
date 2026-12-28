import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import {
  emitTauriEvent,
  installTauriMock,
  type CommandHandlers,
  type TauriMock,
} from "./helpers/tauri-mock";

/** Notes page (F007), against an in-memory copy of the backend's commands. */

interface StoredNote {
  id: string;
  body: string;
  source: string;
  pinned: boolean;
  created_at: number;
  updated_at: number;
}

const DAY = 86_400;
// Noon keeps "yesterday" on the calendar day before, whatever the time zone.
const TODAY_NOON = Math.floor(new Date().setHours(12, 0, 0, 0) / 1000);

const stored = (
  id: string,
  body: string,
  daysAgo: number,
  over: Partial<StoredNote> = {},
): StoredNote => ({
  id,
  body,
  source: "voice",
  pinned: false,
  created_at: TODAY_NOON - daysAgo * DAY,
  updated_at: TODAY_NOON - daysAgo * DAY,
  ...over,
});

const summaryOf = (note: StoredNote) => {
  const [title = "", ...rest] = note.body.trim().split("\n");
  return {
    id: note.id,
    title,
    preview: rest.join(" ").trim(),
    pinned: note.pinned,
    created_at: note.created_at,
    updated_at: note.updated_at,
  };
};

const fold = (text: string) =>
  text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

async function openNotes(
  page: Page,
  initial: StoredNote[],
  handlers: CommandHandlers = {},
) {
  const db = new Map(initial.map((note) => [note.id, note]));
  const disk = { isFull: false };
  const change = (id: unknown, over: Partial<StoredNote>) => {
    const note = { ...db.get(String(id))!, ...over };
    db.set(note.id, note);
    return summaryOf(note);
  };
  const mock: TauriMock = await installTauriMock(page, {
    notes_list: ({ query }) =>
      [...db.values()]
        .filter((note) => fold(note.body).includes(fold(String(query))))
        .sort((a, b) => b.created_at - a.created_at)
        .map(summaryOf),
    note_get: ({ id }) => db.get(String(id)),
    note_create: ({ body }) => {
      const now = Math.floor(Date.now() / 1000);
      const note = stored(`new-${db.size}`, String(body), 0, {
        created_at: now,
        updated_at: now,
      });
      db.set(note.id, note);
      return summaryOf(note);
    },
    note_save: ({ id, body }) => {
      if (disk.isFull) throw new Error("disk full");
      return change(id, {
        body: String(body),
        updated_at: Math.floor(Date.now() / 1000),
      });
    },
    note_set_pinned: ({ id, pinned }) => change(id, { pinned: !!pinned }),
    note_delete: ({ id }) => {
      const note = db.get(String(id));
      db.delete(String(id));
      return note;
    },
    note_restore: ({ note }) => {
      const back = note as StoredNote;
      db.set(back.id, back);
      return summaryOf(back);
    },
    ...handlers,
  });
  await page.goto("/");
  await page.getByTitle("Notes", { exact: true }).click();
  await expect(
    page.getByRole("heading", { level: 1, name: "Notes" }),
  ).toBeVisible();
  return { mock, db, disk };
}

const editor = (page: Page) => page.getByRole("textbox", { name: "Note text" });
const row = (page: Page, title: string) =>
  page.locator(".note-row", { hasText: title });

test.describe("notes page", () => {
  test("groups notes by the day they were made and opens the newest", async ({
    page,
  }) => {
    await openNotes(page, [
      stored("a", "Buy coffee.", 0),
      stored("b", "Call the school\nabout the trip", 1),
      stored("c", "Gift ideas", 5),
      stored("d", "Door code", 40, { pinned: true }),
    ]);

    await expect(page.locator(".notes-group h2")).toHaveText([
      "Pinned",
      "Today",
      "Yesterday",
      "Previous 7 days",
    ]);
    await expect(row(page, "Buy coffee.")).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect(editor(page)).toHaveText("Buy coffee.");
    await expect(row(page, "Call the school")).toContainText("about the trip");
    // FR-007-15: the full date the note was made, and no edition yet.
    const year = String(new Date().getFullYear());
    await expect(page.getByTestId("note-stamp")).toContainText(year);
    await expect(page.getByTestId("note-stamp")).not.toContainText("Edited");
  });

  test("long notes never push the list sideways", async ({ page }) => {
    await openNotes(page, [
      stored("a", `Short\n${"a long preview ".repeat(20)}`, 0),
      stored("b", "one long dictated thought ".repeat(20), 1),
    ]);
    await expect(page.locator(".note-row")).toHaveCount(2);
    const overflow = await page
      .locator(".notes-scroll")
      .evaluate((list) => list.scrollWidth - list.clientWidth);
    expect(overflow).toBe(0);
    await expect(
      page.getByRole("button", { name: "Back to the list" }),
    ).toBeHidden();
  });

  test("editing saves by itself and keeps the note on its day", async ({
    page,
  }) => {
    const { db } = await openNotes(page, [
      stored("a", "Buy coffee.", 0),
      stored("b", "Call the school", 1),
    ]);
    await row(page, "Call the school").click();
    await expect(editor(page)).toHaveText("Call the school");

    await editor(page).click();
    await page.keyboard.press("Control+End");
    await page.keyboard.press("Enter");
    await page.keyboard.type("before noon");

    await expect
      .poll(() => db.get("b")?.body)
      .toBe("Call the school\nbefore noon");
    await expect(row(page, "Call the school")).toContainText("before noon");
    await expect(
      page.locator(".notes-group", { hasText: "Yesterday" }),
    ).toContainText("Call the school");
    await expect(page.getByTestId("note-stamp")).toContainText("Edited on");
  });

  test("leaving in the middle of an edit loses nothing", async ({ page }) => {
    const { db } = await openNotes(page, [
      stored("a", "Buy coffee.", 0),
      stored("b", "Call the school", 1),
    ]);
    await expect(editor(page)).toHaveText("Buy coffee.");
    await editor(page).fill("Buy coffee and milk.");
    // No pause: the 500 ms autosave has not run yet.
    await page.getByTitle("Home", { exact: true }).click();
    await expect.poll(() => db.get("a")?.body).toBe("Buy coffee and milk.");
    await page.getByTitle("Notes", { exact: true }).click();
    await expect(editor(page)).toHaveText("Buy coffee and milk.");

    await editor(page).fill("Buy coffee, milk and bread.");
    await row(page, "Call the school").click();
    await expect(editor(page)).toHaveText("Call the school");
    expect(db.get("a")?.body).toBe("Buy coffee, milk and bread.");
    expect(db.get("b")?.body).toBe("Call the school");
  });

  // AC-007-07.
  test("text that could not be stored stays, and is saved later", async ({
    page,
  }) => {
    const { db, disk } = await openNotes(page, [
      stored("a", "Buy coffee.", 0),
      stored("b", "Call the school", 1),
    ]);
    await expect(editor(page)).toHaveText("Buy coffee.");
    disk.isFull = true;
    await editor(page).fill("Buy coffee and milk.");
    await row(page, "Call the school").click();
    await expect(page.getByText("The note is not saved yet.")).toBeVisible();
    await expect(editor(page)).toHaveText("Buy coffee and milk.");
    await expect(row(page, "Buy coffee.")).toHaveAttribute(
      "aria-current",
      "true",
    );

    await page.getByTitle("Home", { exact: true }).click();
    await page.getByTitle("Notes", { exact: true }).click();
    await expect(editor(page)).toHaveText("Buy coffee and milk.");
    expect(db.get("a")?.body).toBe("Buy coffee.");

    disk.isFull = false;
    await row(page, "Call the school").click();
    await expect(editor(page)).toHaveText("Call the school");
    expect(db.get("a")?.body).toBe("Buy coffee and milk.");
    await expect(page.getByText("The note is not saved yet.")).toBeHidden();
  });

  test("closing the app stores what was just typed", async ({ page }) => {
    const { db } = await openNotes(page, [stored("a", "Buy coffee.", 0)]);
    await expect(editor(page)).toHaveText("Buy coffee.");
    await editor(page).fill("Buy coffee and milk.");
    await emitTauriEvent(page, "app://closing", null);
    await expect.poll(() => db.get("a")?.body).toBe("Buy coffee and milk.");
  });

  test("a new note left blank does not stay in the list", async ({ page }) => {
    const { db } = await openNotes(page, [stored("a", "Buy coffee.", 0)]);
    await page.getByRole("button", { name: "New note" }).click();
    await expect(editor(page)).toBeFocused();
    await page.keyboard.type("Oops");
    await expect(row(page, "Oops")).toBeVisible();
    await editor(page).fill("");
    await row(page, "Buy coffee.").click();
    await expect(page.locator(".note-row")).toHaveCount(1);
    expect([...db.keys()]).toEqual(["a"]);
  });

  test("the microphone shows a voice note already being recorded", async ({
    page,
  }) => {
    await openNotes(page, [], { note_dictation_status: "recording" });
    await expect(
      page.getByRole("button", { name: "Stop and save" }),
    ).toBeVisible();
  });

  test("a new note exists only once it has text", async ({ page }) => {
    const { mock, db } = await openNotes(page, [stored("a", "Buy coffee.", 0)]);
    const newNote = page.getByRole("button", { name: "New note" });
    await newNote.click();
    await expect(editor(page)).toBeFocused();
    await expect(editor(page)).toHaveText("");
    await row(page, "Buy coffee.").click();
    await expect(editor(page)).toHaveText("Buy coffee.");
    expect(mock.calls.some((call) => call.cmd === "note_create")).toBe(false);

    await newNote.click();
    await page.keyboard.type("Party list");
    await page.keyboard.press("Enter");
    await page.keyboard.type("cake");
    await expect(row(page, "Party list")).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect
      .poll(() => [...db.values()].map((note) => note.body))
      .toContain("Party list\ncake");
    expect(
      mock.calls.filter((call) => call.cmd === "note_create"),
    ).toHaveLength(1);
  });

  test("search ignores accents and highlights the match", async ({ page }) => {
    await openNotes(page, [
      stored("a", "Comprar café.", 0),
      stored("b", "Call the school", 1),
    ]);
    await page.getByRole("searchbox", { name: "Search notes" }).fill("cafe");
    await expect(page.locator(".note-row")).toHaveCount(1);
    await expect(page.locator(".note-row mark")).toHaveText("café");

    await page.getByRole("searchbox", { name: "Search notes" }).fill("zebra");
    await expect(page.getByText("No notes found")).toBeVisible();
  });

  test("deleting can be undone, with the pin and the date", async ({
    page,
  }) => {
    const pinned = stored("a", "Door code\n4321", 3, { pinned: true });
    const { db } = await openNotes(page, [pinned, stored("b", "Other", 0)]);
    await row(page, "Door code").click();
    await expect(editor(page)).toContainText("4321");

    await page.getByRole("button", { name: "Delete note" }).click();
    await expect(row(page, "Door code")).toHaveCount(0);
    await expect(editor(page)).toHaveText("Other");
    expect(db.has("a")).toBe(false);

    await page.getByRole("button", { name: "Undo" }).click();
    await expect(
      page.locator(".notes-group", { hasText: "Pinned" }),
    ).toContainText("Door code");
    await expect(editor(page)).toContainText("4321");
    expect(db.get("a")).toEqual(pinned);
  });

  test("pinning moves the note to the top group", async ({ page }) => {
    await openNotes(page, [stored("a", "One", 0), stored("b", "Two", 1)]);
    await row(page, "Two").click();
    await expect(editor(page)).toHaveText("Two");
    await page.getByRole("button", { name: "Pin note", exact: true }).click();
    await expect(
      page.locator(".notes-group", { hasText: "Pinned" }),
    ).toContainText("Two");
    await expect(
      page.getByRole("button", { name: "Unpin note" }),
    ).toBeVisible();
  });

  test("a voice note shows up selected, without closing one being typed", async ({
    page,
  }) => {
    const { mock, db } = await openNotes(page, [stored("a", "Buy coffee.", 0)]);
    await expect(editor(page)).toHaveText("Buy coffee.");

    await page.getByRole("button", { name: "Voice note" }).click();
    expect(mock.calls.map((call) => call.cmd)).toContain(
      "note_toggle_dictation",
    );
    await emitTauriEvent(page, "session://state", {
      session_id: "s",
      state: "recording",
      mode: "note",
      pending: 0,
    });
    await expect(
      page.getByRole("button", { name: "Stop and save" }),
    ).toBeVisible();
    await emitTauriEvent(page, "session://state", {
      session_id: "s",
      state: "done",
      mode: "note",
      pending: 0,
    });

    db.set(
      "v1",
      stored("v1", "Spoken idea", 0, { created_at: TODAY_NOON + 1 }),
    );
    await emitTauriEvent(page, "notes://changed", { note_id: "v1" });
    await expect(editor(page)).toHaveText("Spoken idea");
    await expect(row(page, "Spoken idea")).toHaveAttribute(
      "aria-current",
      "true",
    );

    await editor(page).click();
    db.set(
      "v2",
      stored("v2", "Second idea", 0, { created_at: TODAY_NOON + 2 }),
    );
    await emitTauriEvent(page, "notes://changed", { note_id: "v2" });
    await expect(row(page, "Second idea")).toBeVisible();
    await expect(editor(page)).toHaveText("Spoken idea");
  });

  for (const colorScheme of ["light", "dark"] as const) {
    test(`search results have no axe violations (${colorScheme})`, async ({
      page,
    }) => {
      await page.emulateMedia({ colorScheme });
      await openNotes(page, [
        stored("a", "Buy coffee\nand coffee filters", 0),
        stored("b", "Coffee shop", 1, { updated_at: TODAY_NOON }),
      ]);
      await page.getByRole("searchbox", { name: "Search notes" }).fill("coff");
      await expect(page.locator(".note-row mark").first()).toBeVisible();
      await row(page, "Coffee shop").click();
      await expect(page.getByTestId("note-stamp")).toContainText("Edited on");
      const { violations } = await new AxeBuilder({ page }).analyze();
      expect(violations).toEqual([]);
    });
  }

  test("arrow keys walk the list", async ({ page }) => {
    await openNotes(page, [stored("a", "One", 0), stored("b", "Two", 1)]);
    await row(page, "One").focus();
    await page.keyboard.press("ArrowDown");
    await expect(row(page, "Two")).toBeFocused();
    await expect(editor(page)).toHaveText("Two");
  });

  test("a narrow window shows one column at a time", async ({ page }) => {
    await page.setViewportSize({ width: 680, height: 570 });
    await openNotes(page, [stored("a", "One", 0), stored("b", "Two", 1)]);
    await expect(editor(page)).toBeHidden();
    await row(page, "Two").click();
    await expect(editor(page)).toHaveText("Two");
    await expect(row(page, "Two")).toBeHidden();
    await page.getByRole("button", { name: "Back to the list" }).click();
    await expect(row(page, "Two")).toBeVisible();
  });

  test("without notes, the page teaches the shortcut", async ({ page }) => {
    await openNotes(page, []);
    await expect(
      page.getByRole("heading", { name: "Say it, and the idea stays here" }),
    ).toBeVisible();
    await page.getByRole("button", { name: "Write a note" }).click();
    await expect(editor(page)).toBeFocused();
  });
});
