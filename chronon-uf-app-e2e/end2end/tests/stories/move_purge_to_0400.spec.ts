import { test, expect, seedAuth, openChronon } from "../fixtures";

// Kenji's team owns purge-expired-sessions, so he can move it without asking anyone.
test.describe("story: Move the purge to 04:00", () => {
  test("story-kenji-moves-purge", async ({ page }) => {
    const seeded = await seedAuth(page, "kenji");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.ops_purge_job_id)}`);
    await expect(page.getByTestId("schedule-card-sentence")).toHaveText("Every day at 03:00 UTC", {
      timeout: 60_000,
    });

    await page.getByTestId("edit-schedule-button").getByRole("button").click();
    const dialog = page.getByTestId("schedule-dialog");
    await expect(dialog).toBeVisible({ timeout: 60_000 });
    await dialog.getByTestId("schedule-at").locator("input").fill("04:00");
    await expect(dialog.getByTestId("schedule-sentence")).toHaveText("Every day at 04:00 UTC", {
      timeout: 30_000,
    });
    await page.getByTestId("schedule-dialog-save").getByRole("button").click();
    await expect(page.getByTestId("schedule-card-sentence")).toHaveText("Every day at 04:00 UTC", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("schedule-dialog-error")).toHaveCount(0);
  });
});
