import { test, expect, seedAuth, waitForHydrated, uniqueJobName, openChronon } from "./fixtures";
import type { Page } from "@playwright/test";

/** Opens the job's edit form and returns the Runs at once input and Save button. */
async function openEdit(page: Page) {
  await page.getByTestId("edit-job-button").locator("button").click();
  const fields = page.getByTestId("job-edit-form").getByTestId("concurrency-fields");
  await expect(fields).toBeVisible({ timeout: 60_000 });
  return {
    fields,
    input: fields.getByTestId("runs-at-once").locator("input"),
    save: page.getByTestId("save-job-button").getByRole("button"),
  };
}

test.describe("pw-chronon-runs-at-once", () => {
  test("pw-chronon-runs-at-once-happy-create-then-edit", async ({ page }) => {
    await seedAuth(page, "admin");
    await openChronon(page, "/chronon/jobs/new");
    const name = uniqueJobName("e2e-runs-at-once");
    await page.getByTestId("job-name").locator("input").fill(name);
    const select = page.getByTestId("job-script").locator("select");
    await expect(select.locator('option[value="e2e_echo"]')).toBeAttached({ timeout: 60_000 });
    await select.selectOption("e2e_echo");

    const create = page.getByTestId("concurrency-fields");
    await expect(create.getByTestId("runs-at-once-hint")).toContainText(
      "1 to 10. Counts every run of this job: scheduled, Run now, retries, children.",
    );
    await expect(create.getByRole("radio", { name: /^Skip it/ })).toBeChecked();
    await create.getByTestId("runs-at-once").locator("input").fill("3");
    await create.getByRole("radio", { name: /^Queue it/ }).check();
    await page.getByTestId("create-job").getByRole("button").click();
    await expect(page).toHaveURL(/\/chronon\/jobs\/[^/?]+\?created=1/, { timeout: 60_000 });
    await expect(page.getByTestId("job-detail-runs-at-once")).toHaveText("3", { timeout: 60_000 });

    // The edit form opens on the saved values.
    let edit = await openEdit(page);
    await expect(edit.input).toHaveValue("3");
    await expect(edit.fields.getByRole("radio", { name: /^Queue it/ })).toBeChecked();

    // Out of range: the error sits on the field and Save is off.
    await edit.input.fill("0");
    await expect(edit.fields.getByTestId("runs-at-once")).toContainText("Runs at once is 1 to 10.", {
      timeout: 30_000,
    });
    await expect(edit.save).toBeDisabled();

    await edit.input.fill("5");
    await expect(edit.fields.getByTestId("runs-at-once")).not.toContainText("Runs at once is 1 to 10.");
    await expect(edit.save).toBeEnabled();
    await edit.save.click();
    await expect(page.getByTestId("job-flash")).toContainText(/saved as revision \d+/, {
      timeout: 60_000,
    });
    await expect(page.getByTestId("job-detail-runs-at-once")).toHaveText("5", { timeout: 60_000 });

    // The save survives a reload, with the busy choice kept.
    await page.reload({ waitUntil: "domcontentloaded" });
    await waitForHydrated(page);
    await expect(page.getByTestId("job-detail-runs-at-once")).toHaveText("5", { timeout: 60_000 });
    edit = await openEdit(page);
    await expect(edit.fields.getByRole("radio", { name: /^Queue it/ })).toBeChecked();
  });

  test("pw-chronon-runs-at-once-sad-run-now-on-full-skip-job", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.busy_job_id)}`);
    await page.getByTestId("run-now-button").getByRole("button").click();
    await expect(page.getByTestId("run-now-dialog")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("run-now-facts")).toBeVisible({ timeout: 60_000 });
    await page.getByTestId("run-now-submit").getByRole("button").click();

    const busy = page.getByTestId("run-now-busy");
    await expect(busy).toContainText(`${seeded.fixtures.busy_job_name} runs 1 at once and its`, {
      timeout: 60_000,
    });
    await expect(busy).toContainText(
      "run is still going. It's set to skip when busy, so Run now waits for that run to finish. Edit the job to queue instead.",
    );
    await expect(busy.locator("time[datetime]")).toBeAttached();
    await expect(page.getByTestId("chronon-run-started-notice")).toHaveCount(0);
    await expect(page.locator("body")).not.toContainText("error running server function");
  });

  test("pw-chronon-runs-at-once-happy-waiting-for-a-slot", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, `/chronon/jobs/${encodeURIComponent(seeded.fixtures.queue_full_job_id)}`);
    const card = page.getByTestId("job-overview-recent-runs");
    await expect(card.getByTestId("run-waiting-for-slot")).toHaveText("Waiting for a slot", {
      timeout: 60_000,
    });

    // The Run now dialog says a new run waits instead of promising it starts.
    await page.getByTestId("run-now-button").getByRole("button").click();
    await expect(page.getByTestId("run-now-waits")).toContainText(
      "Every slot is taken: the job runs 1 at once. This run waits until one finishes.",
      { timeout: 60_000 },
    );
  });
});
