import { test, expect, seedAuth, openChronon } from "../fixtures";

// Ines can edit Media's thumbnail job, which includes running it by hand.
test.describe("story: Try to run her job by hand", () => {
  test("story-can-edit-runs-thumbnails", async ({ page }) => {
    const seeded = await seedAuth(page, "ines");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.thumbnails_job_id)}`);
    await expect(page.getByTestId("run-now-button")).toBeVisible({ timeout: 60_000 });
    await page.getByTestId("run-now-button").getByRole("button").click();
    await expect(page.getByTestId("run-now-dialog")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByRole("dialog")).toContainText(`Run ${seeded.fixtures.thumbnails_job_name} now?`);
    await page.getByTestId("run-now-submit").getByRole("button").click();
    await expect(page.getByTestId("chronon-run-started-notice")).toContainText("Run started", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("chronon-error-bar")).toHaveCount(0);
  });

  test("story-no-access-cannot-run-thumbnails", async ({ page }) => {
    const seeded = await seedAuth(page, "kenji");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.thumbnails_job_id)}`);
    await expect(page.getByTestId("chronon-job-detail")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("run-now-denied")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("run-now-button")).toHaveCount(0);
  });
});
