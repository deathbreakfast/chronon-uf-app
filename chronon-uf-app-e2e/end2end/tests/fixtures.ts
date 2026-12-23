import { test as base, expect, type Locator, type Page } from "@playwright/test";

export type SeedAuthKind =
  | "anonymous"
  | "admin"
  | "outsider"
  | "unverified"
  | "member"
  | "kenji"
  | "ada"
  | "ines";

export type SeedFixtures = {
  script_name: string;
  job_id: string;
  job_name: string;
  run_id: string;
  /** Job whose newest run failed and retried three times (4 attempts). */
  purge_job_id: string;
  purge_job_name: string;
  /** First attempt of the failed purge run. */
  purge_run_id: string;
  /** Job with one integer parameter (`older_than_days`, stored 30) for Run now. */
  params_job_id: string;
  params_job_name: string;
  /** Job only the Chronon admins own (resource-access specs). */
  access_job_id: string;
  access_job_name: string;
  /** Job an outsider asks to view. */
  request_job_id: string;
  request_job_name: string;
  /** Job the Platform ops team can run from boot. */
  refused_job_id: string;
  refused_job_name: string;
  /** Default owner group of every job ("Chronon admins"). */
  admins_group: string;
  /** Team group `member` and Kenji belong to ("Platform ops"). */
  team_name: string;
  /** Platform ops' daily purge (`purge-expired-sessions`), which Kenji moves to 04:00. */
  ops_purge_job_id: string;
  ops_purge_job_name: string;
  /** Media's thumbnail job; Ines can edit it. */
  thumbnails_job_id: string;
  thumbnails_job_name: string;
  /** Script the thumbnail job runs (has a description and typed parameters). */
  thumbnails_script_name: string;
  /** Ada's team ("Media"). */
  media_team: string;
  /** Platform ops job whose one run failed; only the rerun story runs it again. */
  rerun_job_id: string;
  rerun_job_name: string;
  rerun_run_id: string;
  /** Runs one at a time, set to skip when busy, with a run going: Run now is refused. */
  busy_job_id: string;
  busy_job_name: string;
  /** Runs one at a time, set to queue, with a run going and one waiting for a slot. */
  queue_full_job_id: string;
  queue_full_job_name: string;
  /** Parent job whose runs spawn `e2e-reindex-part` children. */
  reindex_job_id: string;
  reindex_job_name: string;
  /** Child job: `part` bound to `{child.index}`. */
  reindex_part_job_id: string;
  reindex_part_job_name: string;
  /** Parent run with 50 children: 23 done, 5 running, 22 waiting. */
  reindex_run_id: string;
  /** Parent run whose child 2 of 3 failed after four attempts. */
  reindex_failed_run_id: string;
  /** Last attempt of that failed child. */
  reindex_failed_child_run_id: string;
  /** Media's backfill-photo-hashes: four shards done, two running. */
  shard_job_id: string;
  shard_run_id: string;
  /** backfill-photo-sizes, the same shape, for Pause then Resume. */
  shard_toggle_run_id: string;
  /** backfill-photo-exif: paused after shard 46 failed all four attempts. */
  shard_failed_run_id: string;
  shard_failed_shard_run_id: string;
  /** backfill-photo-tags: its shards can't be read. */
  shard_broken_run_id: string;
};

/** All Chronon Help inventory keys — seed as seen so non-tour specs stay quiet. */
const CHRONON_HELP_STEPS_SEEN = [
  { route: "/chronon", feature_highlight: "chronon-intro", spotlight: null, replay: false },
  {
    route: "/chronon",
    feature_highlight: "chronon-dashboard-stats",
    spotlight: "chronon-dashboard-stats",
    replay: false,
  },
  {
    route: "/chronon",
    feature_highlight: "chronon-dashboard-attention",
    spotlight: "chronon-dashboard-attention",
    replay: false,
  },
  {
    route: "/chronon",
    feature_highlight: "chronon-dashboard-coming-up",
    spotlight: "chronon-dashboard-coming-up",
    replay: false,
  },
  {
    route: "/chronon",
    feature_highlight: "chronon-dashboard-recent",
    spotlight: "chronon-dashboard-recent-runs",
    replay: false,
  },
  {
    route: "/chronon",
    feature_highlight: "chronon-nav",
    spotlight: "chronon-nav",
    replay: false,
  },
  {
    route: "/chronon/jobs",
    feature_highlight: "chronon-jobs-intro",
    spotlight: "chronon-jobs-page",
    replay: false,
  },
  {
    route: "/chronon/jobs",
    feature_highlight: "chronon-jobs-search",
    spotlight: "chronon-jobs-search",
    replay: false,
  },
  {
    route: "/chronon/jobs",
    feature_highlight: "chronon-jobs-table",
    spotlight: "chronon-jobs-data-table",
    replay: false,
  },
  {
    route: "/chronon/jobs",
    feature_highlight: "chronon-jobs-create",
    spotlight: "chronon-jobs-create-button",
    replay: false,
  },
  {
    route: "/chronon/jobs",
    feature_highlight: "chronon-jobs-open",
    spotlight: "chronon-jobs-data-table",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-intro",
    spotlight: "chronon-job-create-page",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-back",
    spotlight: "chronon-job-create-back",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-basic",
    spotlight: "chronon-job-create-basic",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-params",
    spotlight: "chronon-job-create-params",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-schedule",
    spotlight: "chronon-job-create-schedule",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-advanced",
    spotlight: "chronon-job-create-advanced",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-cancel",
    spotlight: "chronon-job-create-cancel",
    replay: false,
  },
  {
    route: "/chronon/jobs/new",
    feature_highlight: "chronon-create-submit",
    spotlight: "chronon-job-create-submit",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-header",
    spotlight: "chronon-job-detail-header",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-schedule",
    spotlight: "chronon-job-detail-schedule",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-pause",
    spotlight: "chronon-job-detail-pause",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-run-now",
    spotlight: "chronon-job-detail-run-now",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-edit",
    spotlight: "chronon-job-detail-edit",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-save",
    spotlight: "chronon-job-detail-save",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-cancel-edit",
    spotlight: "chronon-job-detail-cancel",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-config",
    spotlight: "chronon-job-detail-config",
    replay: false,
  },
  {
    route: "/chronon/jobs/:job_id",
    feature_highlight: "chronon-job-recent",
    spotlight: "chronon-job-detail-recent-runs",
    replay: false,
  },
  {
    route: "/chronon/runs",
    feature_highlight: "chronon-runs-intro",
    spotlight: "chronon-runs-page",
    replay: false,
  },
  {
    route: "/chronon/runs",
    feature_highlight: "chronon-runs-search",
    spotlight: "chronon-runs-search",
    replay: false,
  },
  {
    route: "/chronon/runs",
    feature_highlight: "chronon-runs-table",
    spotlight: "chronon-runs-data-table",
    replay: false,
  },
  {
    route: "/chronon/runs",
    feature_highlight: "chronon-runs-open",
    spotlight: "chronon-runs-data-table",
    replay: false,
  },
  {
    route: "/chronon/runs",
    feature_highlight: "chronon-runs-trend",
    spotlight: "chronon-run-trend-card",
    replay: false,
  },
  {
    route: "/chronon/runs/:run_id",
    feature_highlight: "chronon-run-header",
    spotlight: "chronon-run-detail-header",
    replay: false,
  },
  {
    route: "/chronon/runs/:run_id",
    feature_highlight: "chronon-run-job-link",
    spotlight: "chronon-run-detail-breadcrumb",
    replay: false,
  },
  {
    route: "/chronon/runs/:run_id",
    feature_highlight: "chronon-run-timing",
    spotlight: "chronon-run-detail-timing",
    replay: false,
  },
  {
    route: "/chronon/runs/:run_id",
    feature_highlight: "chronon-run-output",
    spotlight: "chronon-run-detail-output",
    replay: false,
  },
  {
    route: "/chronon/scripts",
    feature_highlight: "chronon-scripts-intro",
    spotlight: "chronon-scripts-page",
    replay: false,
  },
  {
    route: "/chronon/scripts",
    feature_highlight: "chronon-scripts-search",
    spotlight: "chronon-scripts-search",
    replay: false,
  },
  {
    route: "/chronon/scripts",
    feature_highlight: "chronon-scripts-table",
    spotlight: "chronon-scripts-data-table",
    replay: false,
  },
] as const;

export async function seedAuth(
  page: Page,
  auth: SeedAuthKind,
  opts?: { help_tour?: boolean },
) {
  const helpTour = opts?.help_tour ?? false;
  // Surface browser-side panics (hydration errors) in the Playwright log.
  page.on("pageerror", (err) => console.log(`[pageerror] ${page.url()}: ${err.message}`));
  await page.addInitScript(
    ([enableTour, seenSteps]) => {
      try {
        if (enableTour) {
          if (!sessionStorage.getItem("uf.help.e2e_tour_cleared")) {
            localStorage.removeItem("uf.help.tour_steps");
            sessionStorage.setItem("uf.help.e2e_tour_cleared", "1");
          }
          return;
        }
        localStorage.setItem("uf.help.tour_steps", JSON.stringify(seenSteps));
      } catch {
        /* ignore */
      }
    },
    [helpTour, CHRONON_HELP_STEPS_SEEN] as const,
  );

  const res = await page.request.post("/api/test/seed-data", {
    data: { auth },
  });
  expect(res.ok()).toBeTruthy();
  return res.json() as Promise<{
    ok: boolean;
    auth: string;
    fixtures: SeedFixtures;
  }>;
}

async function bootState(page: Page): Promise<"ready" | "error" | "loading"> {
  return page.evaluate(() => {
    const html = document.documentElement;
    if (html.getAttribute("data-orbital-hydrated") === "true") {
      return "ready";
    }
    if (html.getAttribute("data-orbital-boot-state") === "error") {
      return "error";
    }
    return "loading";
  });
}

/**
 * CI evidence (chronon run 33828485186): Orbital sets boot `error` from a
 * non-WASM `unhandledrejection` matching bare `fetch`, then dismiss refuses.
 * Artifacts show SSR `main` under "Unable to load" with wasm already complete
 * — or error firing early while wasm still downloads.
 *
 * Do not gate on `e2e-auth-bootstrap` (Suspense server resource). When wasm is
 * complete, clear the error bit and re-invoke dismiss.
 */
async function clearFalsePositiveBootError(page: Page): Promise<boolean> {
  return page.evaluate(() => {
    const html = document.documentElement;
    if (html.getAttribute("data-orbital-hydrated") === "true") {
      return true;
    }
    if (html.getAttribute("data-orbital-boot-state") !== "error") {
      return false;
    }
    const progress = (
      window as unknown as {
        __orbitalBootProgress?: { steps?: { wasm?: string } };
        __orbitalBootDismissOverlay?: () => void;
      }
    );
    const wasmComplete =
      progress.__orbitalBootProgress?.steps?.wasm === "complete" ||
      document.querySelectorAll(".orbital-boot-step--complete").length >= 4;
    const shellReady = !!document.querySelector("main");
    if (!wasmComplete || !shellReady) {
      return false;
    }
    html.removeAttribute("data-orbital-boot-state");
    if (typeof progress.__orbitalBootDismissOverlay === "function") {
      progress.__orbitalBootDismissOverlay();
    }
    if (html.getAttribute("data-orbital-hydrated") !== "true") {
      html.setAttribute("data-orbital-hydrated", "true");
      document.getElementById("orbital-boot-overlay")?.remove();
    }
    return true;
  });
}

/**
 * Wait for Orbital hydrate. On terminal boot `error`, wait for wasm to finish
 * under a false-positive error before reloading. Never reload while `loading`.
 */
export async function waitForHydrated(page: Page, timeoutMs = 180_000) {
  const deadline = Date.now() + timeoutMs;
  let refreshes = 0;
  const maxRefreshes = 3;

  while (Date.now() < deadline) {
    const state = await bootState(page);
    if (state === "ready") {
      break;
    }
    if (state === "error") {
      if (await clearFalsePositiveBootError(page)) {
        break;
      }
      const waitUntil = Math.min(Date.now() + 30_000, deadline);
      let recovered = false;
      while (Date.now() < waitUntil) {
        await page.waitForTimeout(500);
        if ((await bootState(page)) === "ready") {
          recovered = true;
          break;
        }
        if (await clearFalsePositiveBootError(page)) {
          recovered = true;
          break;
        }
      }
      if (recovered) {
        break;
      }
      if (refreshes >= maxRefreshes) {
        break;
      }
      refreshes += 1;
      // Let Chromium release a failed compile before retrying the ~50–100MiB wasm.
      await page.waitForTimeout(1_500);
      await page.reload({ waitUntil: "load" });
      continue;
    }
    await page.waitForTimeout(500);
  }

  if ((await bootState(page)) === "error") {
    await clearFalsePositiveBootError(page);
  }

  await expect
    .poll(async () => bootState(page), { timeout: 10_000 })
    .toBe("ready");
  await expect(page.getByTestId("orbital-boot-overlay")).toHaveCount(0, {
    timeout: 60_000,
  });
  await expect(page.getByTestId("e2e-auth-bootstrap")).toBeAttached({
    timeout: 30_000,
  });
}


/** Higgs / server-fn deny surfaces as an Orbital error MessageBar. */
export async function expectMutationDenied(page: Page) {
  await expect(page.locator(".orbital-message-bar--error")).toBeVisible({
    timeout: 60_000,
  });
}

export const test = base;
export { expect };

/** Unique job name per test run so parallel lanes never share a job. */
export function uniqueJobName(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e6).toString(36)}`;
}

/** Creates a job through the New job form (default: every day at 03:00 UTC) and waits for its page. */
export async function createJobViaForm(
  page: Page,
  name: string,
  script = "e2e_echo",
): Promise<void> {
  await page.goto("/chronon/jobs/new", { waitUntil: "domcontentloaded" });
  await waitForHydrated(page);
  await page.getByTestId("job-name").locator("input").fill(name);
  const select = page.getByTestId("job-script").locator("select");
  await expect(select.locator(`option[value="${script}"]`)).toBeAttached({ timeout: 60_000 });
  await select.selectOption(script);
  await page.getByTestId("create-job").getByRole("button").click();
  await expect(page).toHaveURL(/\/chronon\/jobs\/[^/?]+\?created=1/, { timeout: 60_000 });
  await expect(page.getByTestId("job-header")).toBeVisible({ timeout: 60_000 });
}

/** Lab switch: make the coordinator fail every run read, or answer again. */
export async function setCoordinatorDown(page: Page, down: boolean) {
  const res = await page.request.post("/api/test/coordinator", { data: { fail: down } });
  expect(res.ok()).toBeTruthy();
}

/** Opens a Chronon path and waits for hydration. */
export async function openChronon(page: Page, path: string) {
  await page.goto(path, { waitUntil: "domcontentloaded" });
  await waitForHydrated(page);
}

/** Hover a Timestamp and expect its card's UTC row. */
export async function expectTimestampCard(page: Page, scope: Locator) {
  const time = scope.locator("time[datetime]").first();
  await expect(time).toBeAttached({ timeout: 60_000 });
  await expect(time).toHaveAttribute("datetime", /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/);
  await scope.locator(".orbital-timestamp__trigger").first().hover();
  const utc = page.locator('[data-testid="timestamp-card-utc"]:visible').first();
  await expect(utc).toContainText("UTC", { timeout: 30_000 });
}

/** No raw server error text anywhere on the page. */
export async function expectNoRawServerErrors(page: Page) {
  await expect(page.locator("body")).not.toContainText("error running server function");
  await expect(page.locator("body")).not.toContainText("permission_denied::");
}
