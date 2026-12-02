import {
  test,
  expect,
  seedAuth,
  openChronon,
  setCoordinatorDown,
  expectNoRawServerErrors,
} from "./fixtures";

test.describe("pw-chronon-errors", () => {
  test("pw-chronon-errors-jobs-load-error-keeps-filters", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, "/chronon/jobs");
    const table = page.getByTestId("chronon-jobs-data-table");
    await expect(table.getByText(seeded.fixtures.job_name)).toBeVisible({ timeout: 60_000 });
    const search = table.locator("input[type='search'], input[type='text']").first();

    await setCoordinatorDown(page, true);
    try {
      await search.fill("e2e");
      const error = table.getByTestId("chronon-list-load-error");
      await expect(error).toContainText("Couldn't load jobs", { timeout: 60_000 });
      await expect(error).toContainText("Your filters are kept.");
      await expectNoRawServerErrors(page);
    } finally {
      await setCoordinatorDown(page, false);
    }
    await table.getByTestId("chronon-list-load-retry").getByRole("button").click();
    await expect(table.getByText(seeded.fixtures.job_name)).toBeVisible({ timeout: 60_000 });
    await expect(search).toHaveValue("e2e");
    await expect(table.getByTestId("chronon-list-load-error")).toHaveCount(0);
  });

  test("pw-chronon-errors-runs-load-error-try-again", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await setCoordinatorDown(page, true);
    try {
      await openChronon(page, "/chronon/runs");
      const table = page.getByTestId("chronon-runs-data-table");
      await expect(table.getByTestId("chronon-list-load-error")).toContainText("Couldn't load runs", {
        timeout: 60_000,
      });
      await expectNoRawServerErrors(page);
    } finally {
      await setCoordinatorDown(page, false);
    }
    const table = page.getByTestId("chronon-runs-data-table");
    await table.getByTestId("chronon-list-load-retry").getByRole("button").click();
    await expect(table.getByText(seeded.fixtures.purge_job_name).first()).toBeVisible({ timeout: 60_000 });
  });

  test("pw-chronon-errors-dashboard-outage-reads-plainly", async ({ page }) => {
    await seedAuth(page, "admin");
    await setCoordinatorDown(page, true);
    try {
      await openChronon(page, "/chronon");
      const outage = page.getByTestId("chronon-dashboard-outage");
      await expect(outage).toContainText("Chronon isn't answering", { timeout: 60_000 });
      await expect(outage).toContainText("Try again in a minute.");
      await expectNoRawServerErrors(page);
    } finally {
      await setCoordinatorDown(page, false);
    }
    await page.getByTestId("chronon-dashboard-retry").getByRole("button").click();
    await expect(page.getByTestId("chronon-dashboard-outage")).toHaveCount(0, { timeout: 60_000 });
  });
});
