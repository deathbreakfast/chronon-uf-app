import { test, expect, seedAuth, openChronon, expectNoRawServerErrors } from "../fixtures";

// Kenji is on call for Platform ops, which owns the purge. The failure leads his dashboard.
test.describe("story: Find out why the session purge failed", () => {
  test("story-kenji-finds-why-purge-failed", async ({ page }) => {
    const seeded = await seedAuth(page, "kenji");
    await openChronon(page, "/chronon");

    const yours = page.getByTestId("chronon-attention-yours");
    await expect(yours).toContainText("Your teams", { timeout: 60_000 });
    const failed = yours
      .locator('[data-testid="chronon-attention-item"][data-kind="failed"]')
      .filter({ hasText: seeded.fixtures.purge_job_name })
      .first();
    await expect(failed).toBeVisible({ timeout: 60_000 });

    await failed.getByTestId("chronon-attention-see-run").getByRole("link").click();
    await expect(page).toHaveURL(/\/chronon\/runs\/[^/]+$/, { timeout: 60_000 });
    await expect(page.getByTestId("chronon-run-stderr")).toContainText("connection refused", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("run-started-at").locator("time[datetime]")).toBeAttached();
    await expectNoRawServerErrors(page);
  });
});
