import { test, expect, seedAuth, openChronon } from "./fixtures";

test.describe("pw-chronon-phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("pw-chronon-phone-dashboard-jobs-job-run", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");

    await openChronon(page, "/chronon");
    await expect(page.getByTestId("chronon-dashboard-attention")).toBeVisible({ timeout: 60_000 });

    await openChronon(page, "/chronon/jobs");
    await expect(page.getByTestId("chronon-jobs-data-table")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("chronon-jobs-data-table").getByText(seeded.fixtures.job_name).first()).toBeVisible({
      timeout: 60_000,
    });

    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.purge_job_id)}`);
    await expect(page.getByTestId("job-header")).toContainText(seeded.fixtures.purge_job_name, {
      timeout: 60_000,
    });

    await openChronon(page, `/chronon/runs/${encodeURIComponent(seeded.fixtures.purge_run_id)}`);
    await expect(page.getByTestId("chronon-run-facts")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("run-started-at").locator("time[datetime]")).toBeAttached();

    // Nothing pushes the page sideways at phone width.
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBeLessThanOrEqual(1);
  });
});
