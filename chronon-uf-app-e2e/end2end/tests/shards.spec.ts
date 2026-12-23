import { test, expect, seedAuth, uniqueJobName, openChronon } from "./fixtures";
import type { Page } from "@playwright/test";

function runPath(runId: string): string {
  return `/chronon/runs/${encodeURIComponent(runId)}`;
}

/** Opens New job, names it, picks the plain lab script and turns sharding on. */
async function startShardedJob(page: Page, name: string) {
  await openChronon(page, "/chronon/jobs/new");
  await page.getByTestId("job-name").locator("input").fill(name);
  const script = page.getByTestId("job-script").locator("select");
  await expect(script.locator('option[value="e2e_echo"]')).toBeAttached({ timeout: 60_000 });
  await script.selectOption("e2e_echo");
  await page.getByTestId("sharding-switch").getByRole("switch").check();
  const card = page.getByTestId("sharding-card");
  await expect(card.getByTestId("shard-cursor").locator("select")).toHaveValue("Photo.id", {
    timeout: 60_000,
  });
  return card;
}

test.describe("pw-chronon-shards", () => {
  test("pw-chronon-shards-happy-create-sharded-job", async ({ page }) => {
    await seedAuth(page, "admin");
    const name = uniqueJobName("e2e-backfill");
    const card = await startShardedJob(page, name);

    await expect(card.getByTestId("shard-cursor-hint")).toHaveText(
      "Indexed, never changes. Photo.id runs from 1 to about 600,000 today.",
    );
    await expect(card.getByTestId("shard-estimate")).toContainText(
      "About 120 shards of 5,000 rows. With 1 at once",
    );
    // Shards always queue, so the busy radios give way to one line.
    await expect(page.getByTestId("on-busy-always-queues")).toBeVisible();

    await page.getByTestId("runs-at-once").locator("input").fill("4");
    await card.getByTestId("shard-rows").locator("input").fill("10000");
    await expect(card.getByTestId("shard-estimate")).toContainText(
      "About 60 shards of 10,000 rows. With 4 at once",
    );
    await card.getByTestId("shard-on-failure").locator("select").selectOption("stop");

    await page.getByTestId("create-job").getByRole("button").click();
    await expect(page).toHaveURL(/\/chronon\/jobs\/[^/?]+\?created=1/, { timeout: 60_000 });
    await expect(page.getByTestId("job-header")).toBeVisible({ timeout: 60_000 });

    // The edit form opens on the saved shard settings.
    await page.getByTestId("edit-job-button").locator("button").click();
    const edit = page.getByTestId("job-edit-form").getByTestId("sharding-card");
    await expect(edit.getByTestId("shard-cursor").locator("select")).toHaveValue("Photo.id", {
      timeout: 60_000,
    });
    await expect(edit.getByTestId("shard-rows").locator("input")).toHaveValue("10000");
    await expect(edit.getByTestId("shard-on-failure").locator("select")).toHaveValue("stop");
    await expect(edit.getByTestId("sharding-switch")).toHaveCount(0);
  });

  test("pw-chronon-shards-sad-unindexed-field", async ({ page }) => {
    await seedAuth(page, "admin");
    const card = await startShardedJob(page, uniqueJobName("e2e-backfill-unindexed"));
    const create = page.getByTestId("create-job").getByRole("button");
    await expect(create).toBeEnabled();

    await card.getByTestId("shard-cursor").locator("select").selectOption("Photo.uploaded_at");
    await expect(card.getByTestId("shard-cursor")).toContainText(
      "Photo.uploaded_at isn't indexed, so every shard would scan the whole table.",
      { timeout: 30_000 },
    );
    await expect(card.getByTestId("shard-cursor-hint")).toHaveCount(0);
    await expect(create).toBeDisabled();

    await card.getByTestId("shard-cursor").locator("select").selectOption("Photo.id");
    await expect(card.getByTestId("shard-cursor")).not.toContainText("isn't indexed");
    await expect(create).toBeEnabled();
  });

  test("pw-chronon-shards-happy-progress", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, runPath(seeded.fixtures.shard_run_id));

    const shards = page.getByTestId("chronon-shards-card");
    await expect(shards.getByTestId("shard-stat-done")).toContainText("Shards done, of about 120", {
      timeout: 60_000,
    });
    await expect(shards.getByTestId("shard-stat-done")).toContainText("4");
    await expect(shards.getByTestId("shard-stat-running")).toContainText("2");
    await expect(shards.getByTestId("shard-stat-failed")).toContainText("0");
    await expect(shards.getByTestId("shard-stat-furthest")).toContainText(
      "Furthest checkpoint, Photo.id",
    );
    await expect(shards.getByTestId("shard-stat-furthest")).toContainText("21,000");
    await expect(shards.getByTestId("shard-cursor-line")).toHaveText(
      "Photo.id ascending, 5,000 rows per shard, 4 at once, a checkpoint every 500 rows.",
    );
    await expect(shards.getByTestId("shard-failed-notice")).toHaveCount(0);
    await expect(page.getByTestId("shard-set-toggle").getByRole("button")).toHaveText("Pause");

    const table = shards.getByTestId("shards-table");
    await expect(table.getByTestId("shard-range")).toHaveCount(6, { timeout: 60_000 });
    // Running shards first, then done ones, furthest first.
    await expect(table.getByTestId("shard-number").first()).toHaveText("6");
    const first = table.getByRole("row").filter({ hasText: "0 to 5,000" });
    await expect(first.getByTestId("shard-checkpoint-cell")).toContainText("Photo.id 4,999");

    // Selecting a shard opens its run in place: the page never reloads.
    await page.evaluate(() => {
      (window as unknown as { __shardMarker?: number }).__shardMarker = 1;
    });
    await first.getByTestId("shard-range").click();
    await expect(page).toHaveURL(/\/chronon\/runs\/[^/?]+$/, { timeout: 60_000 });
    await expect(page.getByTestId("chronon-run-title")).toHaveText("Shard 1 of about 120", {
      timeout: 60_000,
    });
    expect(
      await page.evaluate(
        () => (window as unknown as { __shardMarker?: number }).__shardMarker,
      ),
    ).toBe(1);
    await expect(page.getByTestId("chronon-run-breadcrumb")).toContainText("Shard 1");
    await expect(page.getByTestId("shard-run-range")).toHaveText(
      "Photo.id 0 (included) to 5,000 (excluded)",
    );
  });

  test("pw-chronon-shards-happy-pause-then-resume", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, runPath(seeded.fixtures.shard_toggle_run_id));

    const toggle = page.getByTestId("shard-set-toggle").getByRole("button");
    await expect(toggle).toHaveText("Pause", { timeout: 60_000 });
    await expect(page.getByTestId("shard-set-paused-badge")).toHaveCount(0);

    await toggle.click();
    await expect(page.getByTestId("shard-set-paused-badge")).toBeVisible({ timeout: 60_000 });
    await expect(page.getByTestId("shard-set-caption")).toHaveText(
      "Running shards finish; no new ones start until Resume.",
    );
    await expect(toggle).toHaveText("Resume");

    await toggle.click();
    await expect(page.getByTestId("shard-set-paused-badge")).toHaveCount(0, { timeout: 60_000 });
    await expect(page.getByTestId("shard-set-caption")).toHaveCount(0);
    await expect(toggle).toHaveText("Pause");
  });

  test("pw-chronon-shards-sad-failed-shard-paused-the-set", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, runPath(seeded.fixtures.shard_failed_run_id));

    const notice = page.getByTestId("shard-failed-notice");
    await expect(notice).toContainText("Shard 46 failed, so the backfill paused", {
      timeout: 60_000,
    });
    await expect(notice).toContainText(
      "It got to Photo.id 227,500. Fix the cause, then press Resume: shard 46 starts from its checkpoint and the rest carry on.",
    );
    await expect(page.getByTestId("shard-set-paused-badge")).toBeVisible();
    await expect(page.getByTestId("shard-stat-failed")).toContainText("1");
    await expect(page.getByTestId("shard-set-toggle").getByRole("button")).toHaveText("Resume");

    // The failed shard leads the table; its page says where a retry resumes.
    const failedRow = page.getByTestId("shards-table").getByRole("row").filter({ hasText: "225,000 to 230,000" });
    await expect(failedRow.getByTestId("shard-number")).toHaveText("46", { timeout: 60_000 });
    await expect(failedRow).toContainText("Failed");
    await expect(failedRow.getByTestId("shard-checkpoint-cell")).toContainText("Photo.id 227,500");
    await failedRow.getByTestId("shard-range").click();

    await expect(page).toHaveURL(
      new RegExp(`/chronon/runs/${encodeURIComponent(seeded.fixtures.shard_failed_shard_run_id)}`),
      { timeout: 60_000 },
    );
    await expect(page.getByTestId("chronon-run-title")).toHaveText("Shard 46 of about 120", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("shard-run-caption")).toHaveText(
      "backfill-photo-exif, Photo.id 225,000 to 230,000",
    );
    await expect(page.getByTestId("shard-run-range")).toHaveText(
      "Photo.id 225,000 (included) to 230,000 (excluded)",
    );
    await expect(page.getByTestId("shard-run-resumes-from")).toContainText("Photo.id 227,500");
    await expect(page.getByTestId("shard-run-attempts")).toHaveText(
      "4 of 4, each from the last checkpoint",
    );
    await expect(page.getByText("The script stopped with an error")).toBeVisible();
    await expect(page.getByTestId("chronon-run-stderr")).toContainText("object not found in demo-uploads");
    // A shard's page shows its own facts, not the set's progress.
    await expect(page.getByTestId("chronon-shards-card")).toHaveCount(0);
  });

  test("pw-chronon-shards-sad-load-error", async ({ page }) => {
    const seeded = await seedAuth(page, "admin");
    await openChronon(page, runPath(seeded.fixtures.shard_broken_run_id));
    const error = page.getByTestId("shards-load-error");
    await expect(error).toContainText("Couldn't load shards", { timeout: 60_000 });
    await expect(error.getByRole("button", { name: "Try again" })).toBeVisible();
    await expect(page.getByTestId("shards-loading")).toHaveCount(0);
  });

  test("pw-chronon-shards-sad-no-access", async ({ page }) => {
    const seeded = await seedAuth(page, "outsider");
    await openChronon(page, runPath(seeded.fixtures.shard_run_id));
    const denied = page.getByTestId("chronon-run-denied").getByTestId("access-denied");
    await expect(denied).toBeVisible({ timeout: 60_000 });
    await expect(denied).toHaveAttribute("data-action", "View");
    await expect(page.getByTestId("chronon-shards-card")).toHaveCount(0);
  });
});
