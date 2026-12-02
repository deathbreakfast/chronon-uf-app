import { test, expect, seedAuth, openChronon, expectTimestampCard } from "./fixtures";

test.describe("pw-chronon-timestamps", () => {
  test("pw-chronon-timestamps-runs-table", async ({ page }) => {
    await seedAuth(page, "admin");
    await openChronon(page, "/chronon/runs");
    const cell = page.getByTestId("chronon-runs-data-table").getByTestId("runs-started-cell").first();
    await expectTimestampCard(page, cell);
  });

  test("pw-chronon-timestamps-run-detail", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/runs/${encodeURIComponent(seeded.fixtures.purge_run_id)}`);
    await expectTimestampCard(page, page.getByTestId("run-started-at"));
    await expect(page.getByTestId("run-finished-at").locator("time[datetime]")).toBeAttached();
    await expect(page.getByTestId("chronon-run-facts")).not.toContainText(/\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} UTC/);
  });

  test("pw-chronon-timestamps-jobs-and-dashboard", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, "/chronon/jobs");
    const row = page
      .getByTestId("chronon-jobs-data-table")
      .getByRole("row")
      .filter({ hasText: seeded.fixtures.purge_job_name })
      .first();
    await expect(row.getByTestId("jobs-last-run-cell").locator("time[datetime]")).toBeAttached({
      timeout: 60_000,
    });
    await expect(row.getByTestId("jobs-next-run-cell").locator("time[datetime]").first()).toBeAttached();

    await openChronon(page, "/chronon");
    await expect(
      page.getByTestId("chronon-recent-run-row").first().locator("time[datetime]"),
    ).toBeAttached({ timeout: 60_000 });
  });
});
