import { test, expect, seedAuth, openChronon } from "../fixtures";

// Valence is back; Kenji reruns the failed purge with the values it used. It uses its own
// job so the seeded session purge stays failed for the specs that read it.
test.describe("story: Rerun the purge once Valence is back", () => {
  test("story-kenji-reruns-purge", async ({ page }) => {
    const seeded = await seedAuth(page, "kenji");
    await openChronon(page, `/chronon/runs/${encodeURIComponent(seeded.fixtures.rerun_run_id)}`);

    await page.getByTestId("run-again-button").getByRole("button").click();
    await expect(page.getByTestId("run-now-dialog")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("run-now-param-older_than_days").locator("input")).toHaveValue("30", {
      timeout: 60_000,
    });
    await page.getByTestId("run-now-submit").getByRole("button").click();
    await expect(page.getByTestId("chronon-run-started-notice")).toContainText("Run started", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("chronon-error-bar")).toHaveCount(0);
  });
});
