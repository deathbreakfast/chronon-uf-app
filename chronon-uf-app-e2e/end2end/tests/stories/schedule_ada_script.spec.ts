import { test, expect, seedAuth, openChronon, waitForHydrated } from "../fixtures";

// The Scripts page says what Ada's script does, and Schedule it starts a job with it picked.
test.describe("story: Schedule Ada's thumbnail script", () => {
  test("story-schedule-thumbnail-script", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, "/chronon/scripts");
    await expect(page.getByTestId("chronon-scripts-page")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("chronon-scripts-page")).toContainText(
      "Code the site registers for Chronon to run. A job runs one of these.",
    );
    const row = page
      .getByTestId("chronon-scripts-data-table")
      .locator("[role='row'], [role='group']")
      .filter({ hasText: seeded.fixtures.thumbnails_script_name })
      .first();
    await expect(row).toContainText("Makes thumbnails for new uploads.", { timeout: 60_000 });
    await expect(row).toContainText("bucket (text), max_width (whole number)");
    await expect(row.getByTestId("scripts-used-by-cell")).toContainText(seeded.fixtures.thumbnails_job_name);
    await expect(row.getByTestId("scripts-name-cell")).toHaveAttribute("title", /Signature hash/);

    await row.getByTestId("scripts-schedule-it").getByRole("button").click();
    await expect(page).toHaveURL(
      new RegExp(`/chronon/jobs/new\\?script=${seeded.fixtures.thumbnails_script_name}`),
      { timeout: 60_000 },
    );
    await waitForHydrated(page);
    await expect(page.getByTestId("job-script").locator("select")).toHaveValue(
      seeded.fixtures.thumbnails_script_name,
      { timeout: 60_000 },
    );
  });
});
