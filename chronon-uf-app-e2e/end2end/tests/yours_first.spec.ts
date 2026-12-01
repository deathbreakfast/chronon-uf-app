import { type Page } from "@playwright/test";
import { test, expect, seedAuth, openChronon, type SeedFixtures } from "./fixtures";

/** The fixture jobs in the order the jobs table shows them. */
async function jobOrder(page: Page, fixtures: SeedFixtures): Promise<string[]> {
  const table = page.getByTestId("chronon-jobs-data-table");
  await expect(table.getByTestId("jobs-owner-cell").first()).toBeVisible({ timeout: 60_000 });
  const names = [
    fixtures.job_name,
    fixtures.purge_job_name,
    fixtures.params_job_name,
    fixtures.ops_purge_job_name,
    fixtures.thumbnails_job_name,
    fixtures.access_job_name,
    fixtures.request_job_name,
    fixtures.refused_job_name,
  ];
  const rows = await table.getByRole("row").allInnerTexts();
  return rows
    .map((text) => names.find((n) => text.includes(n)))
    .filter((n): n is string => n !== undefined);
}

test.describe("pw-chronon-yours-first", () => {
  test("pw-chronon-yours-first-two-teams-see-different-orders", async ({ page }) => {
    let seeded = await seedAuth(page, "kenji");
    await openChronon(page, "/chronon/jobs");
    const table = page.getByTestId("chronon-jobs-data-table");
    const kenjiFirst = table.getByRole("row").filter({ has: page.getByTestId("jobs-owner-cell") }).first();
    await expect(kenjiFirst).toContainText(/purge/, { timeout: 60_000 });
    await expect(kenjiFirst.getByTestId("jobs-yours-badge")).toHaveText("Yours");
    const kenjiOrder = await jobOrder(page, seeded.fixtures);

    seeded = await seedAuth(page, "ada");
    await openChronon(page, "/chronon/jobs");
    const adaFirst = table.getByRole("row").filter({ has: page.getByTestId("jobs-owner-cell") }).first();
    await expect(adaFirst).toContainText(seeded.fixtures.thumbnails_job_name, { timeout: 60_000 });
    await expect(adaFirst.getByTestId("jobs-yours-badge")).toHaveText("Yours");
    const adaOrder = await jobOrder(page, seeded.fixtures);
    expect(adaOrder).not.toEqual(kenjiOrder);
  });

  // The owning team shows to readers who can see a job's access (Gauge shows it to owners).
  test("pw-chronon-yours-first-owner-column-names-the-team", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, "/chronon/jobs");
    const table = page.getByTestId("chronon-jobs-data-table");
    const purge = table.getByRole("row").filter({ hasText: seeded.fixtures.purge_job_name }).first();
    await expect(purge.getByTestId("jobs-owner-cell")).toContainText(seeded.fixtures.team_name, {
      timeout: 60_000,
    });
    const thumbs = table.getByRole("row").filter({ hasText: seeded.fixtures.thumbnails_job_name }).first();
    await expect(thumbs.getByTestId("jobs-owner-cell")).toContainText(seeded.fixtures.media_team);
  });

  test("pw-chronon-yours-first-only-yours-hides-other-teams", async ({ page }) => {
    const seeded = await seedAuth(page, "ada");
    await openChronon(page, "/chronon/jobs");
    const table = page.getByTestId("chronon-jobs-data-table");
    await expect(table.getByText(seeded.fixtures.job_name)).toBeVisible({ timeout: 60_000 });

    await page.getByTestId("jobs-show-select").locator("select").selectOption("mine");
    await expect(page).toHaveURL(/show=mine/, { timeout: 30_000 });
    await expect(table.getByText(seeded.fixtures.thumbnails_job_name)).toBeVisible({ timeout: 60_000 });
    await expect(table.getByText(seeded.fixtures.job_name)).toHaveCount(0, { timeout: 60_000 });
    await expect(table.getByText(seeded.fixtures.purge_job_name)).toHaveCount(0);

    // The choice is kept in the URL.
    await page.reload({ waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("jobs-show-select").locator("select")).toHaveValue("mine", {
      timeout: 60_000,
    });
    await expect(table.getByText(seeded.fixtures.job_name)).toHaveCount(0, { timeout: 60_000 });

    await page.getByTestId("jobs-show-select").locator("select").selectOption("all");
    await expect(table.getByText(seeded.fixtures.job_name)).toBeVisible({ timeout: 60_000 });
  });

  test("pw-chronon-yours-first-needs-attention-splits-teams", async ({ page }) => {
    const seeded = await seedAuth(page, "kenji");
    await openChronon(page, "/chronon");
    await expect(page.getByTestId("chronon-attention-yours")).toContainText(seeded.fixtures.purge_job_name, {
      timeout: 60_000,
    });
  });
});
