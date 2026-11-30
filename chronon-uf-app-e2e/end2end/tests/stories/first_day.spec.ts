import { test, expect, seedAuth, openChronon } from "../fixtures";

// Lucas (the lab's `member`) looks around on his first day: he sees how much he can see,
// opens a job he has no access to, and finds how to ask for it.
test.describe("story: Look around Chronon on his first day", () => {
  test("story-member-first-day", async ({ page }) => {
    const seeded = await seedAuth(page, "member");
    await openChronon(page, "/chronon");
    const notice = page.getByTestId("chronon-member-notice");
    await expect(notice).toContainText(/You can see \d+ of \d+ jobs/, { timeout: 60_000 });
    await expect(notice).toContainText("leave out jobs you can't view");
    await notice.getByRole("button", { name: "Open Jobs" }).click();
    await expect(page).toHaveURL(/\/chronon\/jobs$/, { timeout: 60_000 });

    const row = page
      .getByTestId("chronon-jobs-data-table")
      .getByRole("row")
      .filter({ hasText: seeded.fixtures.job_name })
      .first();
    await expect(row.getByTestId("jobs-your-access")).toHaveText("No access", { timeout: 60_000 });
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.job_id)}`);
    const denied = page.getByTestId("access-denied").first();
    await expect(denied).toBeVisible({ timeout: 60_000 });
    await expect(denied.getByTestId("access-denied-request")).toBeVisible();
  });

  test("story-unverified-member-opens-a-job", async ({ page }) => {
    const seeded = await seedAuth(page, "unverified");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.job_id)}`);
    await expect(page.getByTestId("chronon-job-detail")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("job-header")).toContainText(seeded.fixtures.job_name, {
      timeout: 60_000,
    });
    await expect(page.getByTestId("email-verification-required-empty-state")).toHaveCount(0);
  });
});
