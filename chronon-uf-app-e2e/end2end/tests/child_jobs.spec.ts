import { test, expect, seedAuth, waitForHydrated, uniqueJobName, openChronon } from "./fixtures";
import type { Page } from "@playwright/test";

/** Opens the create form on the child script, spawned by the seeded parent job. */
async function startChildJob(page: Page, parentName: string, prefix: string) {
  await openChronon(page, "/chronon/jobs/new");
  const name = uniqueJobName(prefix);
  await page.getByTestId("job-name").locator("input").fill(name);
  const script = page.getByTestId("job-script").locator("select");
  await expect(script.locator('option[value="e2e_reindex_part"]')).toBeAttached({ timeout: 60_000 });
  await script.selectOption("e2e_reindex_part");
  await page.getByTestId("schedule-type").getByRole("radio", { name: "When a parent job spawns it" }).check();
  const parent = page.getByTestId("child-parent").locator("select");
  await expect(parent.locator("option", { hasText: parentName })).toBeAttached({ timeout: 60_000 });
  await parent.selectOption({ label: parentName });
  return name;
}

/** Child 7's row, and not child 17's or 27's. */
const SEVEN = /(^|\D)7 of 50/;

test.describe("pw-chronon-child-jobs", () => {
  test("pw-chronon-child-jobs-happy-bind-from-drawer", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await startChildJob(page, seeded.fixtures.reindex_job_name, "e2e-child");

    // `part` is marked #[bind], so it starts on From the run with child.index.
    const part = page.getByTestId("param-part");
    await expect(part.getByRole("radio", { name: "From the run" })).toBeChecked({ timeout: 60_000 });
    await expect(page.getByTestId("param-part-run-value").locator("input")).toHaveValue("child.index");
    await expect(page.getByTestId("param-part-hint")).toHaveText("Child 7 of 50 gets 6.");

    // `parts` comes from the run too, picked in the drawer.
    await page.getByTestId("param-parts").getByRole("radio", { name: "From the run" }).check();
    await page.getByTestId("run-values-button").getByRole("button").click();
    const drawer = page.getByTestId("run-values-drawer");
    await expect(drawer).toBeVisible({ timeout: 30_000 });
    await drawer.getByTestId("run-value-child.count").getByRole("button").click();
    await expect(page.getByTestId("param-parts-run-value").locator("input")).toHaveValue("child.count");
    await expect(page.getByTestId("param-parts-hint")).toHaveText("Child 7 of 50 gets 50.");

    await page.getByTestId("param-batch_size").locator("input").last().fill("500");
    await expect(page.getByTestId("param-preview")).toContainText("part");

    await page.getByTestId("create-job").getByRole("button").click();
    await expect(page).toHaveURL(/\/chronon\/jobs\/[^/?]+\?created=1/, { timeout: 60_000 });
    await expect(page.getByTestId("schedule-card")).toContainText(
      `When ${seeded.fixtures.reindex_job_name} spawns it`,
      { timeout: 60_000 },
    );
  });

  test("pw-chronon-child-jobs-sad-unknown-run-value", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await startChildJob(page, seeded.fixtures.reindex_job_name, "e2e-child-typo");

    await page.getByTestId("param-parts").getByRole("radio", { name: "From the run" }).check();
    const parts = page.getByTestId("param-parts-run-value").locator("input");
    await parts.fill("child.total");
    await parts.press("Tab");
    await expect(parts).toHaveValue("child.total");
    await page.getByTestId("param-batch_size").locator("input").last().fill("500");
    await page.getByTestId("create-job").getByRole("button").click();

    // The server's check comes back on the field, with the name it probably meant.
    await expect(page.getByTestId("param-parts")).toContainText(
      "There's no run value called child.total. Did you mean child.count?",
      { timeout: 60_000 },
    );
    await expect(page).toHaveURL(/\/chronon\/jobs\/new/);
  });

  test("pw-chronon-child-jobs-happy-parent-run-children", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/runs/${encodeURIComponent(seeded.fixtures.reindex_run_id)}`);
    await waitForHydrated(page);

    const card = page.getByTestId("children-card");
    await expect(card).toBeVisible({ timeout: 60_000 });
    await expect(card.getByTestId("children-progress-line")).toHaveText("23 of 50 done.");
    await expect(card.getByTestId("children-done")).toContainText("23");
    await expect(card.getByTestId("children-running")).toContainText("5");
    await expect(card.getByTestId("children-waiting")).toContainText("22");
    await expect(card.getByTestId("children-failed")).toContainText("0");
    await expect(card.getByTestId("children-edit-child-job")).toContainText(
      `Edit ${seeded.fixtures.reindex_part_job_name}`,
    );

    // Filtering refetches the table without reloading the card.
    const table = card.getByTestId("children-table");
    await expect(table.getByRole("row").filter({ hasText: SEVEN })).toHaveCount(1, { timeout: 60_000 });
    await card.getByTestId("children-filter").locator("select").selectOption("running");
    await expect(table.getByRole("row").filter({ hasText: /(^|\D)24 of 50/ })).toHaveCount(1, { timeout: 60_000 });
    await expect(table.getByRole("row").filter({ hasText: SEVEN })).toHaveCount(0);
    await expect(page.getByTestId("children-loading")).toHaveCount(0);
    await card.getByTestId("children-filter").locator("select").selectOption("all");

    await table.getByRole("row").filter({ hasText: SEVEN }).click();
    await expect(page.getByTestId("chronon-run-title")).toHaveText("Child 7 of 50", { timeout: 60_000 });
    await expect(page.getByTestId("chronon-run-breadcrumb")).toContainText(seeded.fixtures.reindex_job_name);
    await expect(page.getByTestId("run-parent-link")).toBeVisible();
    const partRow = page.getByTestId("child-param-part");
    await expect(partRow).toContainText("child.index");
    await expect(partRow).toContainText("6");
    await expect(page.getByTestId("child-run-values")).toBeVisible();
  });

  test("pw-chronon-child-jobs-happy-run-failed-child-again", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/runs/${encodeURIComponent(seeded.fixtures.reindex_failed_child_run_id)}`);
    await waitForHydrated(page);

    await expect(page.getByTestId("chronon-run-title")).toHaveText("Child 2 of 3", { timeout: 60_000 });
    await expect(page.getByTestId("run-again-button")).toHaveCount(0);
    await page.getByTestId("run-child-again-button").getByRole("button").click();
    const notice = page.getByTestId("chronon-run-started-notice");
    await expect(notice).toBeVisible({ timeout: 60_000 });
    await notice.getByTestId("chronon-run-started-open").getByRole("link").click();
    await expect(page).not.toHaveURL(new RegExp(seeded.fixtures.reindex_failed_child_run_id), {
      timeout: 60_000,
    });
    await expect(page.getByTestId("run-parameters")).toContainText("part", { timeout: 60_000 });
  });
});
