//! Pure backend contracts for the Chronon ops UI server surface.
//!
//! DTO shapes and pure mapping/validation helpers that `chronon-app` `#[server]` functions
//! call after resolving Higgs and Chronon coordinator request context. Keeps job, run,
//! script, schedule, and dashboard contracts unit-testable without a Leptos host or UI graph.
//!
//! ## Features
//!
//! - **Id validation** — Validates job ids, names, run ids, and script names so blank,
//!   oversized, or path-unsafe values fail closed before coordinator lookups.
//!   [Get started](#validate-ids)
//! - **Job/run/schedule mapping** — Builds UI DTOs from coordinator jobs and runs and applies
//!   cron or run-once schedules on create, without performing Chronon IO.
//!   [Get started](#map-job-run-schedule)
//! - **Schedule sentences and previews** — Describes any five- or six-field cron in plain
//!   English with [`describe`], lists upcoming runs with [`next_runs`] (the Chronon scheduler's
//!   own math), and names the bad field in a [`FieldError`]. [Get started](#schedule-sentences)
//! - **Dashboard aggregates** — Provides KPI counters for jobs and today's runs via
//!   [`dashboard_stats_from_jobs_and_runs`], the Needs attention list via
//!   [`attention_from`], and the next runs across jobs via [`coming_up_from`].
//!   [Get started](#dashboard-kpis)
//! - **Revision history** — Names who saved each revision, sums up what changed, and writes
//!   each revision's settings as `key: value` lines for a diff via [`describe_revisions`].
//! - **Ops path encoding** — Builds percent-encoded path segments for `/chronon` hrefs via
//!   [`encode_ops_path_segment`], [`chronon_job_path`], [`chronon_run_path`], and related
//!   helpers.
//! - **`DataTable` query adapters** — Supports quick-search and structured filters for job, run,
//!   and script tables via [`apply_jobs_page_query`], [`apply_runs_page_query`], and
//!   [`apply_scripts_page_query`].
//! - **Job param redaction** — Clears params and schedule fields for non-admin job
//!   list/detail DTOs via [`redact_job_params_for_non_admin`].
//!   [Get started](#redact-job-params)
//!
//! ## Validate ids
//!
//! Id validation checks path and query parameters before they reach Chronon IO, so blank or
//! path-unsafe values fail closed instead of breaking routing. [`validate_job_id`],
//! [`validate_run_id`], [`validate_job_name`], and [`validate_script_name`] run in
//! `chronon-app` server functions ahead of coordinator lookups — call them in custom wrappers
//! when you add new read paths that accept path or query parameters.
//!
//! **Prerequisites:** None beyond importing this crate; validators are synchronous and
//! return [`Result<(), ChrononIdError>`].
//!
//! ```rust,ignore
//! use chronon_backend::{
//!     validate_job_id, validate_run_id, validate_job_name, ChrononIdError,
//! };
//!
//! validate_job_id("job-1").expect("valid job");
//! assert_eq!(
//!     validate_job_id("").unwrap_err(),
//!     ChrononIdError::EmptyJobId
//! );
//! validate_run_id("run-1").expect("valid run");
//! validate_job_name("nightly-sync").expect("valid name");
//! ```
//!
//! On success validators return `Ok(())` and the trimmed id is safe for lookup. Blank,
//! oversized, control-character, slash, backslash, or `.` / `..` names map to typed
//! [`ChrononIdError`] variants with operator-facing messages.
//!
//! ## Map job run schedule
//!
//! Job/run/schedule mapping turns coordinator jobs and runs into serde-friendly DTOs the UI
//! can render without touching Chronon internals. [`backend_job_to_job`] shapes job
//! list/detail rows; [`model_run_to_app_run`] builds run history with a resolved job name;
//! [`build_create_job_model`] and [`apply_create_schedule`] wire cron or run-once schedules
//! when operators create jobs. Call these after you already hold coordinator rows in memory —
//! typically inside `chronon-app` `#[server]` handlers that assemble list or detail responses.
//!
//! **Prerequisites:** Caller already loaded jobs and runs from the coordinator for mapping
//! helpers — these functions do not perform IO except schedule parsing inside
//! [`apply_create_schedule`].
//!
//! ```rust,ignore
//! use chronon_backend::{
//!     backend_job_to_job, model_run_to_app_run, build_create_job_model,
//!     apply_create_schedule, CreateJobRequest, CreateJobScheduleType,
//! };
//! use chronon_core::{Job as CoreJob, Run as CoreRun, RunStatus};
//! use chrono::Utc;
//!
//! let core_job = CoreJob::new("nightly-sync", "reports.export");
//! let job = backend_job_to_job(core_job);
//! assert_eq!(job.name, "nightly-sync");
//!
//! let core_run = CoreRun {
//!     run_id: "run-1".into(),
//!     job_id: Some("job-1".into()),
//!     status: RunStatus::Success,
//!     scheduled_for: Utc::now(),
//!     ..Default::default()
//! };
//! let run = model_run_to_app_run(core_run, "nightly-sync".into());
//! assert_eq!(run.job_name, "nightly-sync");
//!
//! let payload = CreateJobRequest {
//!     job_name: "nightly-sync".into(),
//!     script_name: "reports.export".into(),
//!     schedule_type: CreateJobScheduleType::Manual,
//!     cron_expr: None,
//!     timezone: None,
//!     run_once_at: None,
//!     params: serde_json::json!({}),
//!     concurrency: 1,
//!     on_busy: chronon_backend::OnBusy::Skip,
//!     timeout_seconds: 60,
//!     max_retries: 0,
//!     sharding: None,
//! };
//! let mut new_job = build_create_job_model(&payload, "sig-hash".into())?;
//! apply_create_schedule(&mut new_job, &payload)?;
//! assert_eq!(new_job.job_name, "nightly-sync");
//! ```
//!
//! On success helpers return populated [`Job`] or [`Run`] rows ready for JSON serialization.
//! Schedule helpers return [`ChrononScheduleError`] when cron or run-once inputs are missing
//! or invalid — match variants in tests; map Display text into `ServerFnError` at the UI
//! boundary.
//!
//! ```rust
//! use chronon_backend::{
//!     build_create_job_model, CreateJobRequest, CreateJobScheduleType, ChrononScheduleError,
//! };
//!
//! let payload = CreateJobRequest {
//!     job_name: "cron-job".into(),
//!     script_name: "reports.export".into(),
//!     schedule_type: CreateJobScheduleType::Cron,
//!     cron_expr: Some("  ".into()),
//!     timezone: None,
//!     run_once_at: None,
//!     params: serde_json::json!({}),
//!     concurrency: 1,
//!     on_busy: chronon_backend::OnBusy::Skip,
//!     timeout_seconds: 60,
//!     max_retries: 0,
//!     pool: None,
//!     owned_by: None,
//!     parent_job_id: None,
//!     child_policy: None,
//!     sharding: None,
//! };
//! assert!(matches!(
//!     build_create_job_model(&payload, "sig".into()),
//!     Err(ChrononScheduleError::MissingCron)
//! ));
//! ```
//!
//! ## Schedule sentences
//!
//! The ops UI shows every schedule as a sentence in the job's timezone, with its next runs.
//! [`describe`] builds the sentence, [`next_runs`] asks `chronon_scheduler::CronExpr` for the
//! upcoming times, and [`validate_cron`] reports the first wrong field so a form can mark it.
//!
//! ```rust
//! use chrono::{TimeZone, Utc};
//! use chronon_backend::{describe, next_runs, validate_cron, ScheduleField};
//!
//! assert_eq!(describe("0 3 * * *", "UTC").unwrap(), "Every day at 03:00 UTC");
//! let from = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
//! assert_eq!(next_runs("0 3 * * *", "UTC", from, 3).len(), 3);
//! assert_eq!(
//!     validate_cron("0 3 * * *", "Mars/Olympus").unwrap_err().field,
//!     ScheduleField::Timezone
//! );
//! ```
//!
//! ## Dashboard KPIs
//!
//! Dashboard aggregates package job counts and run outcomes into a single
//! [`DashboardStats`] value for the ops landing page, without UI-specific formatting.
//! [`dashboard_stats_from_jobs_and_runs`] takes in-memory job and run slices plus the
//! current time; [`attention_from`] and [`coming_up_from`] build the Needs attention and
//! Coming up cards from the same slices. Chart bucketing lives in
//! [`run_stats_series_from_runs`] after the caller loads run rows. Call this when a dashboard server function has already loaded those slices from the
//! coordinator.
//!
//! **Prerequisites:** Caller supplies in-memory job and run slices from coordinator queries —
//! these helpers do not call Chronon.
//!
//! ```rust,ignore
//! use chronon_backend::{dashboard_stats_from_jobs_and_runs, DashboardStats};
//! use chronon_core::{Job as CoreJob, Run as CoreRun};
//! use chrono::Utc;
//!
//! let jobs: Vec<CoreJob> = vec![CoreJob::new("nightly-sync", "reports.export")];
//! let runs: Vec<CoreRun> = vec![];
//! let stats: DashboardStats = dashboard_stats_from_jobs_and_runs(&jobs, &runs, Utc::now());
//! assert_eq!(stats.total_jobs, 1);
//! assert_eq!(stats.active_jobs, 1);
//! ```
//!
//! On success `stats` carries `total_jobs`, `active_jobs`, `total_runs_today`,
//! `running_now`, `failing_jobs` and `worked_24h_permille`, consumed by `chronon-app`
//! dashboard server functions.
//!
//! ## Worker pools
//!
//! A job's `pool` names the Chronon worker pool that claims its runs; `None`
//! means [`DEFAULT_POOL`]. The host lists the pools it offers through a
//! [`ChrononPoolProvider`] in Leptos context, and create/update server functions
//! call [`resolve_job_pool`] so a crafted request can't park runs in a pool no
//! worker drains. A job already stored in a pool the host stopped offering keeps
//! it until an operator picks another.
//!
//! ```rust
//! use chronon_backend::{resolve_job_pool, ChrononPoolPickRow};
//!
//! let offered = vec![ChrononPoolPickRow {
//!     id: "chronon-mve-a".into(),
//!     label: "chronon-mve-a".into(),
//!     detail: String::new(),
//! }];
//! assert_eq!(
//!     resolve_job_pool(Some("chronon-mve-a"), None, &offered).unwrap().as_deref(),
//!     Some("chronon-mve-a"),
//! );
//! assert_eq!(resolve_job_pool(Some(""), Some("chronon-mve-a"), &offered).unwrap(), None);
//! assert!(resolve_job_pool(Some("nobody-drains-this"), None, &offered).is_err());
//! ```
//!
//! ## Redact job params
//!
//! Job list/detail responses keep names and script identity visible to any
//! signed-in Chronon viewer, while script parameters and cron belong to operators
//! with `ChrononAdmin`. Call [`redact_job_params_for_non_admin`] after mapping a
//! coordinator job into a UI [`Job`] and before returning it from a server
//! function. Pass `is_admin` from the session's `ChrononAdmin` check.
//!
//! **Prerequisites:** An in-memory [`Job`] DTO (no Chronon IO in this helper).
//!
//! ```rust
//! use chronon_backend::{redact_job_params_for_non_admin, Job, JobStatus};
//!
//! let job = Job {
//!     id: "job-1".into(),
//!     name: "nightly".into(),
//!     script_name: "reports.export".into(),
//!     cron: "0 0 * * * *".into(),
//!     status: JobStatus::Active,
//!     revision: 1,
//!     last_run_at: None,
//!     last_run_status: None,
//!     next_run_at: Some("2026-01-02T00:00:00Z".into()),
//!     timezone: Some("UTC".into()),
//!     params: serde_json::json!({"token": "secret"}),
//!     pool: None,
//!     schedule_text: "Every hour".into(),
//!     last_run_attempts: None,
//!     owner_label: String::new(),
//!     system_owned: false,
//!     your_access: String::new(),
//!     concurrency: 1,
//!     timeout_ms: None,
//!     retry_max_attempts: 0,
//!     retry_base_delay_ms: 0,
//!     yours: false,
//!     owner_team: String::new(),
//!     parent_job_id: None,
//!     child_policy: None,
//!     sharding: None,
//!     on_busy: chronon_backend::OnBusy::Skip,
//!     always_queues: false,
//! };
//! let redacted = redact_job_params_for_non_admin(job, false);
//! assert_eq!(redacted.params, serde_json::json!({}));
//! assert!(redacted.cron.is_empty());
//! assert_eq!(redacted.name, "nightly");
//! ```
//!
//! Non-admin callers get empty `params` / `cron` and cleared schedule fields.
//! Admins (`is_admin = true`) receive the job unchanged. Related:
//! [`redact_job_revision`] strips actor and params from revision snapshots for callers
//! that can't view the job.
//! Interactive `run_now` on platform System jobs is refused in `chronon-app`
//! (schedule-only); this helper does not implement that gate.
//!
//! ## Examples
//!
//! Start with [Validate ids](#validate-ids) or [Redact job params](#redact-job-params).
//! This crate's unit and integ suites are listed in `docs/VERIFICATION.md`.
//! Runnable host: `examples/protected-chronon-host` (auth + dashboard KPIs).

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod access;
mod bindings;
mod children;
mod dashboard;
mod lookup;
mod map;
mod page_query;
mod pools;
mod revision;
mod runs;
mod schedule;
mod shards;
mod types;
mod validate;

pub use access::{
    core_job_resource_id, job_resource_id, parse_refused, refused_note, refused_text,
    run_error_message, run_refusal, RunRefusal, CHRONON_JOB_KIND, REFUSED_PREFIX,
};
pub use bindings::{
    binding_of, check_job_params, flatten_run_values, likely_run_value, pickable_run_values,
    preview_child_label, preview_child_values, preview_value, run_value_groups, run_value_template,
    value_text, ParentJobOption, ParentRunSample, RunValueGroup, TemplateFieldError,
    PREVIEW_CHILD_INDEX, PREVIEW_DEFAULT_COUNT, TEMPLATE_ERROR_PREFIX,
};
pub use children::{
    child_actor_words, child_place, child_runs_as, filter_child_rows, fold_set_runs, output_rows,
    param_rows, run_value_rows, summarize_child_set, ChildFilter, ChildOf, ChildRunRow,
    ChildSetSummary, ParamRow, ThenLine,
};
pub use chronon_core::{Cursor, CursorOrder, OnShardFailure};
pub use dashboard::{
    align_run_bucket, attention_from, coming_up_from, dashboard_stats_from_jobs_and_runs,
    day_time_label, run_bucket_granularity, run_stats_series_from_runs, scheduler_tick,
    utc_start_of_day, RunBucketGranularity,
};
pub use lookup::{
    find_job_by_id, find_job_by_name, find_run_by_id, find_script_by_name,
    resolve_job_id_from_list, sort_jobs_by_name, sort_scripts_by_name,
};
pub use map::{
    backend_job_to_job, chronon_run_status_to_ui, fill_last_run, job_status_label,
    model_run_to_app_run, normalized_params, parse_script_params, recent_run_from_model,
    run_status_label, run_status_of,
};
pub use page_query::{
    apply_jobs_page_query, apply_runs_page_query, apply_scripts_page_query, jobs_page,
    order_jobs_for, runs_page_needs_memory_scan,
};
pub use pools::{
    default_chronon_pool_rows, effective_job_pool, resolve_job_pool, ChrononPoolPickRow,
    ChrononPoolProvider, UnknownPoolError, DEFAULT_POOL,
};
pub use revision::{
    describe_revisions, redact_job_params_for_non_admin, redact_job_revision,
    redact_revision_snapshot, revision_settings_text, revision_summary,
};
pub use runs::{
    active_runs, actor_is_system, actor_person_id, apply_run_summary_query, busy_error_text,
    coerce_script_param, day_label, describe_cron, duration_words, find_run_group, fold_runs,
    group_runs, if_it_fails_words, is_schedule_fire_time, job_week, last_run_of,
    mark_waiting_for_slot, param_field_text, parse_busy_error, retry_caption, run_attempts,
    run_now_user_ids, run_title, runs_caption, schedule_line, started_by, started_by_label,
    summarize_group, waiting_for_slot, when_words, RunGroup, RunResultFilter, RunTimeFilter,
    RunsTableFilters, BUSY_ERROR_PREFIX,
};
pub use schedule::{
    actor_label, actor_label_named, actor_user_id, apply_create_schedule,
    apply_update_payload_to_job, build_create_job_model, child_schedule_text, describe,
    describe_run_once, is_system_actor, next_runs, parse_run_once_datetime, parse_runs_at_once,
    pause_info_from_revisions, preview_schedule_at, recompute_next_run_for_cron, revision_conflict,
    schedule_text_for_job, validate_cron, ChrononScheduleError, FieldError, PauseInfo,
    ScheduleField, SchedulePreview, CHILD_SCHEDULE_TEXT, MANUAL_SCHEDULE_TEXT, MAX_RUNS_AT_ONCE,
};
pub use shards::{
    cursor_error_text, cursor_field_option, cursor_line, cursor_value_text, estimate_shards,
    fold_shard_runs, group_thousands, not_indexed_text, on_shard_failure_from_key,
    on_shard_failure_key, on_shard_failure_label, parse_checkpoint_every, parse_cursor_error,
    parse_rows_per_shard, shard_estimate_text, shard_run_facts, shard_set_view, shard_title,
    shard_values_of, CursorFieldOption, FailedShardNotice, ShardRow, ShardRunFacts, ShardSetView,
    CURSOR_ERROR_PREFIX, MAX_ROWS_PER_SHARD,
};
pub use types::{
    Attention, AttentionItem, AttentionKind, ChildActor, ChildPolicy, ComingUpRun,
    CreateJobRequest, CreateJobScheduleType, DashboardChartPoint, DashboardChartSeries,
    DashboardStats, DayResult, Job, JobRevision, JobStatus, JobWeek, JobWeekDay, JobsShow,
    LastRunFailure, OnBusy, OnChildFailure, OnParentRetry, ParentWaits, RecentRun, Run, RunAttempt,
    RunDetail, RunNowFacts, RunStatus, RunSummary, Script, ScriptParam, Sharding, StartedBy,
    UpdateJobOutcome, UpdateJobRequest, JOBS_PAGE_SIZE, JOB_RUNS_PAGE_SIZE, RUNS_PAGE_SIZE,
    SCRIPTS_PAGE_SIZE,
};
pub use validate::{
    chronon_job_path, chronon_run_path, encode_ops_path_segment, validate_job_id,
    validate_job_id_or_name, validate_job_name, validate_run_id, validate_script_name,
    ChrononIdError, MAX_CHRONON_ID_CHARS,
};

#[cfg(test)]
#[path = "unit_tests.rs"]
mod tests;
