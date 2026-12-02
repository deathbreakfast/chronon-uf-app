import { test, expect, seedAuth, createJobViaForm, uniqueJobName } from "../fixtures";

// Each revision says who saved it and when, with the time on a Timestamp.
test.describe("story: Check the job's earlier revision", () => {
  test("story-check-earlier-revision", async ({ page }) => {
    await seedAuth(page, "admin");
    await createJobViaForm(page, uniqueJobName("e2e-revision"));
    await page.getByTestId("edit-job-button").locator("button").click();
    const select = page.getByTestId("job-edit-pool").locator("select");
    await expect(select).toBeVisible({ timeout: 60_000 });
    await select.selectOption("e2e-pool-a");
    await page.getByTestId("save-job-button").locator("button").click();
    await expect(page.getByTestId("job-detail-pool")).toHaveText("e2e-pool-a", { timeout: 60_000 });

    await page.getByTestId("job-tabs").getByRole("tab", { name: "History" }).click();
    const rows = page.getByTestId("job-tab-history").getByTestId("job-history-row");
    await expect(rows).toHaveCount(2, { timeout: 60_000 });
    const first = rows.filter({ hasText: "Revision 1" });
    await expect(first.locator("time[datetime]")).toBeAttached();
    await first.click();
    await expect(page.getByTestId("job-tab-history")).toContainText("Created the job");
  });
});
