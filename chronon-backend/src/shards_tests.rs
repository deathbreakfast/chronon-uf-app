use chrono::{TimeZone, Utc};
use chronon_core::{
    Cursor, CursorFieldInfo, CursorOrder, Job as CoreJob, OnShardFailure, Run as CoreRun,
    RunStatus as CoreRunStatus, RunTrigger, RunValues, ShardSet, ShardSetSummary, ShardValues,
    Sharding,
};
use serde_json::{json, Value};

use super::*;
use crate::types::RunStatus;

fn sharding() -> Sharding {
    Sharding {
        cursor: Cursor {
            field: "Photo.id".into(),
            order: CursorOrder::Ascending,
        },
        rows_per_shard: 5_000,
        checkpoint_every: 500,
        on_shard_failure: OnShardFailure::PauseAfterRetries,
    }
}

fn backfill_job() -> CoreJob {
    let mut job = CoreJob::new("backfill-photo-hashes", "backfill_photo_hashes");
    job.job_id = "job-backfill".into();
    job.concurrency = 4;
    job.set_sharding(&sharding());
    job
}

fn set(paused: bool) -> ShardSet {
    let mut set = ShardSet::new("parent", "job-backfill", "Photo.id", json!(0), 5_000);
    set.set_id = "set-1".into();
    set.end = Some(json!(599_999));
    set.paused = paused;
    set.checkpoints_json = json!({"43": 219_999, "45": 227_500, "46": 231_000});
    set
}

/// Attempt `attempt` of shard `index` (zero-based).
fn shard_run(id: &str, index: u32, attempt: i32, status: CoreRunStatus) -> CoreRun {
    let job = backfill_job();
    let when = Utc.with_ymd_and_hms(2026, 11, 24, 8, 15, 0).unwrap()
        + chrono::Duration::minutes(i64::from(index) * 10 + i64::from(attempt));
    let mut run = CoreRun::new("backfill_photo_hashes", when);
    run.run_id = id.into();
    run.job_id = Some(job.job_id.clone());
    run.parent_run_id = Some("parent".into());
    run.child_set_id = Some("set-1".into());
    run.child_index = i32::try_from(index).ok();
    run.attempt = attempt;
    run.status = status;
    let start = i64::from(index) * 5_000;
    let mut values = RunValues::top_level(&run, &job, RunTrigger::Shard);
    values.shard = Some(ShardValues {
        index,
        number: index + 1,
        count: Some(120),
        cursor_field: "Photo.id".into(),
        start: json!(start),
        end: json!(start + 5_000),
        size: 5_000,
        resume_from: json!(start),
    });
    run.run_values_json = serde_json::to_value(values).unwrap();
    run
}

fn summary(paused: bool, done: u32, running: u32, failed: u32) -> ShardSetSummary {
    ShardSetSummary {
        set: set(paused),
        total: Some(120),
        done,
        running,
        queued: 0,
        failed,
        furthest_checkpoint: Some(json!(245_500)),
    }
}

#[test]
fn group_thousands_groups_digits() {
    assert_eq!(group_thousands(0), "0");
    assert_eq!(group_thousands(999), "999");
    assert_eq!(group_thousands(5_000), "5,000");
    assert_eq!(group_thousands(245_500), "245,500");
    assert_eq!(group_thousands(-1_234_567), "-1,234,567");
}

#[test]
fn cursor_value_text_formats_numbers_and_text() {
    assert_eq!(cursor_value_text(&json!(227_500)), "227,500");
    assert_eq!(cursor_value_text(&json!("2026-11-24")), "2026-11-24");
    assert_eq!(cursor_value_text(&Value::Null), "");
}

#[test]
fn indexed_field_hint_says_what_it_holds() {
    let option = cursor_field_option(&CursorFieldInfo {
        field: "Photo.id".into(),
        indexed: true,
        bounds: Some((json!(1), json!(600_000))),
    });
    assert!(option.indexed);
    assert_eq!(option.span, Some(600_000));
    assert_eq!(
        option.hint,
        "Indexed, never changes. Photo.id runs from 1 to about 600,000 today."
    );
}

#[test]
fn indexed_field_without_rows_says_so() {
    let option = cursor_field_option(&CursorFieldInfo {
        field: "Photo.id".into(),
        indexed: true,
        bounds: None,
    });
    assert_eq!(option.span, None);
    assert!(option.hint.contains("has no rows yet"), "{}", option.hint);
}

#[test]
fn unindexed_field_has_no_hint_sad() {
    let option = cursor_field_option(&CursorFieldInfo {
        field: "Photo.uploaded_at".into(),
        indexed: false,
        bounds: Some((json!(1), json!(10))),
    });
    assert!(!option.indexed);
    assert_eq!(option.hint, "");
    assert!(not_indexed_text("Photo.uploaded_at").contains("isn't indexed"));
}

#[test]
fn estimate_rounds_up() {
    assert_eq!(estimate_shards(600_000, 5_000), 120);
    assert_eq!(estimate_shards(600_001, 5_000), 121);
    assert_eq!(estimate_shards(10, 0), 10);
    assert_eq!(
        shard_estimate_text(Some(600_000), 5_000, 4),
        "About 120 shards of 5,000 rows. With 4 at once, each shard sees shard.start, shard.end and shard.resume_from."
    );
    assert!(shard_estimate_text(None, 5_000, 4).starts_with("Shards of 5,000 rows"));
    assert!(shard_estimate_text(Some(10), 5_000, 1).starts_with("About 1 shard of"));
}

#[test]
fn rows_and_checkpoint_parse_in_range() {
    assert_eq!(parse_rows_per_shard(" 5000 "), Ok(5_000));
    assert!(parse_rows_per_shard("0").is_err());
    assert!(parse_rows_per_shard("lots").is_err());
    assert!(parse_rows_per_shard("1000001").is_err());
    assert_eq!(parse_checkpoint_every("500", 5_000), Ok(500));
    assert_eq!(parse_checkpoint_every("0", 5_000), Ok(0));
    assert!(parse_checkpoint_every("6000", 5_000).is_err());
}

#[test]
fn on_shard_failure_keys_round_trip() {
    for value in [
        OnShardFailure::Continue,
        OnShardFailure::PauseAfterRetries,
        OnShardFailure::Stop,
    ] {
        assert_eq!(
            on_shard_failure_from_key(on_shard_failure_key(value)),
            value
        );
    }
    assert_eq!(
        on_shard_failure_label(OnShardFailure::Continue),
        "Carry on with the rest"
    );
}

#[test]
fn cursor_error_round_trips_through_a_server_error() {
    let text = cursor_error_text("Photo.uploaded_at", "the field isn't indexed");
    let wrapped = format!("error running server function: {text}");
    let message = parse_cursor_error(&wrapped).expect("cursor error");
    assert!(
        message.starts_with("Photo.uploaded_at isn't indexed"),
        "{message}"
    );
    assert!(parse_cursor_error("Failed to create job: boom").is_none());
    let missing = cursor_error_text("Photo.x", "no cursor source is registered for this field");
    assert!(missing.contains("can't walk Photo.x"), "{missing}");
}

#[test]
fn cursor_line_describes_the_walk() {
    assert_eq!(
        cursor_line(&sharding(), 4),
        "Photo.id ascending, 5,000 rows per shard, 4 at once, a checkpoint every 500 rows."
    );
}

#[test]
fn fold_keeps_each_shards_latest_attempt_failed_first() {
    let runs = vec![
        shard_run("s44", 43, 1, CoreRunStatus::Success),
        shard_run("s46a", 45, 1, CoreRunStatus::Failed),
        shard_run("s46b", 45, 2, CoreRunStatus::Failed),
        shard_run("s47", 46, 1, CoreRunStatus::Running),
        shard_run("s45", 44, 1, CoreRunStatus::Success),
    ];
    let rows = fold_shard_runs(&runs, &set(true));
    let ids: Vec<&str> = rows.iter().map(|r| r.run_id.as_str()).collect();
    assert_eq!(ids, vec!["s46b", "s47", "s45", "s44"]);
    let failed = &rows[0];
    assert_eq!(failed.number, 46);
    assert_eq!(failed.result, RunStatus::Failed);
    assert_eq!(failed.attempts, 2);
    assert_eq!(failed.range, "225,000 to 230,000");
    assert_eq!(failed.checkpoint, "Photo.id 227,500");
    assert_eq!(rows[3].checkpoint, "Photo.id 219,999");
    assert_eq!(rows[2].checkpoint, "");
}

#[test]
fn fold_skips_runs_of_other_sets() {
    let mut other = shard_run("x", 1, 1, CoreRunStatus::Success);
    other.child_set_id = Some("set-2".into());
    assert_eq!(fold_shard_runs(&[other], &set(false)), Vec::new());
}

#[test]
fn view_counts_and_progress_in_progress() {
    let job = backfill_job();
    let view = shard_set_view(&summary(false, 46, 4, 0), Some(&job), &[], true);
    assert_eq!(view.done_label, "Shards done, of about 120");
    assert!((view.progress - 46.0 / 120.0).abs() < 1e-9);
    assert_eq!(view.furthest_label, "Furthest checkpoint, Photo.id");
    assert_eq!(view.furthest_value, "245,500");
    assert_eq!(
        view.cursor_line,
        "Photo.id ascending, 5,000 rows per shard, 4 at once, a checkpoint every 500 rows."
    );
    assert!(!view.paused);
    assert_eq!(view.paused_caption, "");
    assert!(view.failed_notice.is_none());
}

#[test]
fn paused_set_with_a_failed_shard_says_where_it_got_to() {
    let runs = vec![
        shard_run("s46", 45, 4, CoreRunStatus::Failed),
        shard_run("s45", 44, 1, CoreRunStatus::Success),
    ];
    let rows = fold_shard_runs(&runs, &set(true));
    let view = shard_set_view(&summary(true, 50, 0, 1), Some(&backfill_job()), &rows, true);
    let notice = view.failed_notice.expect("notice");
    assert_eq!(notice.title, "Shard 46 failed, so the backfill paused");
    assert!(
        notice.body.starts_with("It got to Photo.id 227,500."),
        "{}",
        notice.body
    );
    assert!(view.paused_caption.contains("until Resume"));
}

#[test]
fn paused_set_without_failures_has_no_notice() {
    let view = shard_set_view(&summary(true, 50, 0, 0), Some(&backfill_job()), &[], false);
    assert!(view.failed_notice.is_none());
    assert!(view.paused);
    assert!(!view.can_pause);
}

#[test]
fn unknown_total_reads_plainly() {
    let mut s = summary(false, 3, 1, 0);
    s.total = None;
    s.furthest_checkpoint = None;
    let view = shard_set_view(&s, None, &[], true);
    assert_eq!(view.done_label, "Shards done");
    assert!(view.progress.abs() < f64::EPSILON);
    assert_eq!(view.furthest_value, "None yet");
    assert_eq!(view.cursor_line, "Photo.id, 5,000 rows per shard.");
}

#[test]
fn shard_run_facts_give_range_and_resume_point() {
    let run = shard_run("s46", 45, 4, CoreRunStatus::Failed);
    let s = summary(true, 50, 0, 1);
    let facts = shard_run_facts(
        &run,
        Some(&s),
        4,
        "backfill-photo-hashes",
        "Run at 08:15 today".into(),
    )
    .expect("shard run");
    assert_eq!(facts.title, "Shard 46 of about 120");
    assert_eq!(facts.short_title, "Shard 46");
    assert_eq!(
        facts.range,
        "Photo.id 225,000 (included) to 230,000 (excluded)"
    );
    assert_eq!(facts.resumes_from, "Photo.id 227,500");
    assert_eq!(facts.attempts, "4 of 4, each from the last checkpoint");
    assert_eq!(
        facts.caption,
        "backfill-photo-hashes, Photo.id 225,000 to 230,000"
    );
    assert_eq!(facts.parent_run_id, "parent");
}

#[test]
fn shard_run_facts_fall_back_to_the_runs_start() {
    let run = shard_run("s2", 1, 1, CoreRunStatus::Running);
    let facts = shard_run_facts(&run, None, 1, "j", String::new()).expect("shard run");
    assert_eq!(facts.resumes_from, "Photo.id 5,000");
    assert_eq!(facts.attempts, "1 of 1");
}

#[test]
fn plain_run_has_no_shard_facts() {
    let run = CoreRun::new("s", Utc::now());
    assert!(shard_run_facts(&run, None, 1, "j", String::new()).is_none());
    assert_eq!(shard_title(3, None), "Shard 3");
}

#[test]
fn create_stores_sharding_and_queues() {
    let payload = crate::CreateJobRequest {
        job_name: "backfill".into(),
        script_name: "backfill_photo_hashes".into(),
        schedule_type: crate::CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: json!({}),
        concurrency: 4,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 60,
        max_retries: 3,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: Some(sharding()),
    };
    let job = crate::build_create_job_model(&payload, "sig".into()).expect("build");
    assert_eq!(job.sharding().unwrap(), Some(sharding()));
    assert_eq!(job.on_busy, crate::OnBusy::Queue);
    assert_eq!(crate::backend_job_to_job(job).sharding, Some(sharding()));
}

#[test]
fn create_refuses_blank_cursor_field_sad() {
    let mut bad = sharding();
    bad.cursor.field = "  ".into();
    let payload = crate::CreateJobRequest {
        job_name: "backfill".into(),
        script_name: "backfill_photo_hashes".into(),
        schedule_type: crate::CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: json!({}),
        concurrency: 4,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 60,
        max_retries: 3,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: Some(bad),
    };
    let err = crate::build_create_job_model(&payload, "sig".into()).expect_err("blank");
    assert!(matches!(err, crate::ChrononScheduleError::Sharding(_)));
}

#[test]
fn runs_table_shows_a_sharded_run_once_without_its_shards() {
    let mut parent = CoreRun::new(
        "backfill_photo_hashes",
        Utc.with_ymd_and_hms(2026, 11, 24, 8, 0, 0).unwrap(),
    );
    parent.run_id = "parent".into();
    parent.job_id = Some("job-backfill".into());
    parent.status = CoreRunStatus::Running;
    let mut retried = shard_run("s2-retry", 2, 2, CoreRunStatus::Success);
    retried.root_run_id = Some("s2".into());
    let runs = vec![
        parent,
        shard_run("s0", 0, 1, CoreRunStatus::Success),
        shard_run("s2", 2, 1, CoreRunStatus::Failed),
        retried,
    ];
    let rows = crate::fold_runs(
        &runs,
        &[backfill_job()],
        &std::collections::HashMap::<String, String>::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].root_run_id, "parent");
    assert_eq!(rows[0].attempts, 1);
}

#[test]
fn a_shard_run_is_not_a_retry_of_its_parent() {
    let run = shard_run("s0", 0, 1, CoreRunStatus::Success);
    let group = crate::find_run_group(std::slice::from_ref(&run), "s0").unwrap();
    assert_eq!(group.len(), 1);
    assert!(!matches!(
        crate::started_by(
            &run,
            "parent",
            Some(&backfill_job()),
            &std::collections::HashMap::<String, String>::new()
        ),
        crate::types::StartedBy::Retry { .. }
    ));
}
