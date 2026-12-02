import { test, expect, seedAuth, openChronon } from "../fixtures";

// The weekly export was paused for a migration; it's done, so it goes back on schedule.
test.describe("story: Resume the weekly export", () => {
  test("story-resume-weekly-export", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.params_job_id)}`);
    const toggle = page.getByTestId("pause-resume-button").getByRole("button");
    await expect(toggle).toHaveText(/Pause/, { timeout: 60_000 });
    await toggle.click();
    await page.getByTestId("pause-dialog-confirm").getByRole("button").click();

    const banner = page.getByTestId("paused-banner");
    await expect(banner).toContainText("Paused by Ada Admin", { timeout: 60_000 });
    await expect(banner.locator("time[datetime]").first()).toBeAttached();

    await page.getByTestId("paused-banner-resume").getByRole("button").click();
    await expect(page.getByTestId("resume-run-once")).toBeVisible({ timeout: 30_000 });
    await page.getByTestId("pause-dialog-confirm").getByRole("button").click();
    await expect(page.getByTestId("paused-banner")).toHaveCount(0, { timeout: 60_000 });
    await expect(page.getByTestId("pause-resume-button").getByRole("button")).toHaveText(/Pause/);
  });
});
