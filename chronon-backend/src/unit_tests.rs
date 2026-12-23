use chrono::{TimeZone, Timelike, Utc};
use chronon_core::{Job as CoreJob, Run as CoreRun, RunStatus as CoreRunStatus};
use orbital_data::DataValue;
use orbital_paging::{FilterLogicWire, FilterQuery, FilterRuleParam, PageRequest};

use super::*;

fn sample_job(name: &str, script: &str, status: JobStatus) -> Job {
    Job {
        id: format!("id-{name}"),
        name: name.into(),
        script_name: script.into(),
        cron: "0 * * * *".into(),
        status,
        revision: 1,
        last_run_at: None,
        last_run_status: None,
        next_run_at: None,
        timezone: None,
        params: serde_json::json!({}),
        pool: None,
        schedule_text: String::new(),
        last_run_attempts: None,
        owner_label: String::new(),
        system_owned: false,
        your_access: String::new(),
        concurrency: 1,
        timeout_ms: None,
        retry_max_attempts: 0,
        retry_base_delay_ms: 0,
        yours: false,
        owner_team: String::new(),
        parent_job_id: None,
        child_policy: None,
        sharding: None,
        on_busy: crate::OnBusy::Skip,
        always_queues: false,
    }
}

fn sample_run(id: &str, job_name: &str, status: RunStatus) -> Run {
    Run {
        id: id.into(),
        job_id: "j1".into(),
        job_name: job_name.into(),
        status,
        started_at: "2026-01-01T00:00:00Z".into(),
        finished_at: None,
        duration_ms: None,
        logs: None,
        stderr: None,
        error_message: None,
        parent_run_id: None,
    }
}

fn sample_core_run(
    id: &str,
    status: CoreRunStatus,
    scheduled_for: chrono::DateTime<Utc>,
) -> CoreRun {
    let mut run = CoreRun::for_job("job-1", "cleanup", scheduled_for);
    run.run_id = id.into();
    run.status = status;
    run
}

#[test]
fn validate_job_id_accepts_id_happy_path() {
    validate_job_id("job-1").expect("id");
    validate_job_id("  nightly.cleanup  ").expect("trimmed dotted name as id");
}

#[test]
fn validate_job_id_rejects_blank_sad() {
    assert_eq!(
        validate_job_id("").expect_err("blank"),
        ChrononIdError::EmptyJobId
    );
    assert!(ChrononIdError::EmptyJobId.to_string().contains("required"));
}

#[test]
fn validate_job_id_rejects_slash_control_dotdot_sad() {
    assert_eq!(
        validate_job_id("a/b").expect_err("slash"),
        ChrononIdError::UnsafeJobId
    );
    assert_eq!(
        validate_job_id("a\\b").expect_err("backslash"),
        ChrononIdError::UnsafeJobId
    );
    assert_eq!(
        validate_job_id("a\tb").expect_err("control"),
        ChrononIdError::UnsafeJobId
    );
    assert_eq!(
        validate_job_id("..").expect_err("dotdot"),
        ChrononIdError::UnsafeJobId
    );
    assert_eq!(
        validate_job_id(".").expect_err("dot"),
        ChrononIdError::UnsafeJobId
    );
}

#[test]
fn validate_job_id_rejects_oversized_sad() {
    let oversized = "a".repeat(MAX_CHRONON_ID_CHARS + 1);
    assert_eq!(
        validate_job_id(&oversized).expect_err("too long"),
        ChrononIdError::JobIdTooLong
    );
}

#[test]
fn validate_run_id_accepts_id_happy_path() {
    validate_run_id("run-1").expect("id");
}

#[test]
fn validate_run_id_rejects_blank_sad() {
    assert_eq!(
        validate_run_id("  ").expect_err("whitespace"),
        ChrononIdError::EmptyRunId
    );
}

#[test]
fn validate_run_id_rejects_control_sad() {
    assert_eq!(
        validate_run_id("run\nid").expect_err("control"),
        ChrononIdError::UnsafeRunId
    );
}

#[test]
fn validate_job_name_accepts_trimmed_happy_path() {
    validate_job_name("  nightly  ").expect("trimmed");
}

#[test]
fn validate_job_name_rejects_blank_sad() {
    assert_eq!(
        validate_job_name("   ").expect_err("whitespace"),
        ChrononIdError::EmptyJobName
    );
}

#[test]
fn validate_job_name_rejects_slash_sad() {
    assert_eq!(
        validate_job_name("a/b").expect_err("slash"),
        ChrononIdError::UnsafeJobName
    );
}

#[test]
fn validate_script_name_rejects_blank_sad() {
    assert_eq!(
        validate_script_name("").expect_err("blank"),
        ChrononIdError::EmptyScriptName
    );
}

#[test]
fn validate_script_name_rejects_oversized_sad() {
    let oversized = "a".repeat(MAX_CHRONON_ID_CHARS + 1);
    assert_eq!(
        validate_script_name(&oversized).expect_err("too long"),
        ChrononIdError::ScriptNameTooLong
    );
}

#[test]
fn validate_job_id_or_name_rejects_blank_sad() {
    assert_eq!(
        validate_job_id_or_name(" ").expect_err("whitespace"),
        ChrononIdError::EmptyJobIdOrName
    );
}

#[test]
fn validate_job_id_or_name_rejects_slash_sad() {
    assert_eq!(
        validate_job_id_or_name("job/1").expect_err("slash"),
        ChrononIdError::UnsafeJobIdOrName
    );
}

#[test]
fn encode_ops_path_segment_encodes_slash_and_space_happy_path() {
    assert_eq!(encode_ops_path_segment("orders"), "orders");
    assert_eq!(encode_ops_path_segment("a/b"), "a%2Fb");
    assert_eq!(encode_ops_path_segment("a b"), "a%20b");
    assert_eq!(encode_ops_path_segment("a\\b"), "a%5Cb");
}

#[test]
fn chronon_ops_paths_encode_segments_happy_path() {
    assert_eq!(chronon_job_path("a/b"), "/chronon/jobs/a%2Fb");
    assert_eq!(chronon_run_path("r/1"), "/chronon/runs/r%2F1");
}

#[test]
fn find_job_by_id_resolves_exact_happy_path() {
    let jobs = vec![
        sample_job("alpha", "cleanup", JobStatus::Active),
        sample_job("beta", "report", JobStatus::Paused),
    ];
    let found = find_job_by_id(&jobs, "id-beta").expect("listed");
    assert_eq!(found.name, "beta");
}

#[test]
fn find_job_by_id_unknown_is_none_sad() {
    let jobs = vec![sample_job("alpha", "cleanup", JobStatus::Active)];
    assert!(find_job_by_id(&jobs, "__chronon_missing_job__").is_none());
}

#[test]
fn find_run_by_id_resolves_exact_happy_path() {
    let runs = vec![
        sample_run("r1", "alpha", RunStatus::Completed),
        sample_run("r2", "beta", RunStatus::Failed),
    ];
    let found = find_run_by_id(&runs, "r2").expect("listed");
    assert_eq!(found.job_name, "beta");
}

#[test]
fn find_run_by_id_unknown_is_none_sad() {
    let runs = vec![sample_run("r1", "alpha", RunStatus::Completed)];
    assert!(find_run_by_id(&runs, "__chronon_missing_run__").is_none());
}

#[test]
fn resolve_job_id_from_list_prefers_id_then_name_happy_path() {
    let jobs = vec![sample_job("alpha", "cleanup", JobStatus::Active)];
    assert_eq!(
        resolve_job_id_from_list(&jobs, "id-alpha").as_deref(),
        Some("id-alpha")
    );
    assert_eq!(
        resolve_job_id_from_list(&jobs, "alpha").as_deref(),
        Some("id-alpha")
    );
}

#[test]
fn sort_jobs_by_name_orders_lexicographically_happy_path() {
    let mut jobs = vec![
        sample_job("zeta", "a", JobStatus::Active),
        sample_job("alpha", "b", JobStatus::Active),
    ];
    sort_jobs_by_name(&mut jobs);
    assert_eq!(jobs[0].name, "alpha");
    assert_eq!(jobs[1].name, "zeta");
}

#[test]
fn normalized_params_replaces_null_happy_path() {
    assert_eq!(
        normalized_params(serde_json::Value::Null),
        serde_json::json!({})
    );
}

#[test]
fn parse_script_params_parses_signature_happy_path() {
    let parsed = parse_script_params(r#"{"resource_id":"String","force":"bool"}"#);
    assert_eq!(parsed.len(), 2);
    assert!(parsed
        .iter()
        .any(|p| p.name == "resource_id" && p.param_type == "String"));
}

#[test]
fn parse_script_params_invalid_json_empty_sad() {
    assert_eq!(parse_script_params("not-json").len(), 0);
}

#[test]
fn parse_run_once_datetime_accepts_rfc3339_happy_path() {
    parse_run_once_datetime("2026-01-25T03:00:00Z").expect("rfc3339");
}

#[test]
fn parse_run_once_datetime_rejects_invalid_sad() {
    let err = parse_run_once_datetime("not-a-date").expect_err("bad");
    assert!(matches!(err, ChrononScheduleError::InvalidRunOnce));
    assert!(err.to_string().contains("Invalid run-once"), "{err}");
}

#[test]
fn build_create_job_model_manual_defaults_happy_path() {
    let payload = CreateJobRequest {
        job_name: "nightly-cleanup".into(),
        script_name: "cleanup_script".into(),
        schedule_type: CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: serde_json::json!({"retain_days": 7}),
        concurrency: 99,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 120,
        max_retries: 55,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let job = build_create_job_model(&payload, "sig-hash".into()).expect("build");
    assert_eq!(job.job_name, "nightly-cleanup");
    assert_eq!(job.concurrency, 10);
    assert_eq!(job.timeout_ms, Some(120_000));
    assert!(job.next_run_at.is_none());
}

#[test]
fn build_create_job_model_rejects_empty_job_name_sad() {
    let payload = CreateJobRequest {
        job_name: "   ".into(),
        script_name: "cleanup_script".into(),
        schedule_type: CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: serde_json::json!({}),
        concurrency: 1,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 60,
        max_retries: 0,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let err = build_create_job_model(&payload, "sig".into()).expect_err("blank name");
    assert!(matches!(err, ChrononScheduleError::Id(_)));
    assert!(err.to_string().contains("required"), "{err}");
}

#[test]
fn build_create_job_model_rejects_empty_cron_sad() {
    let payload = CreateJobRequest {
        job_name: "cron-job".into(),
        script_name: "cleanup_script".into(),
        schedule_type: CreateJobScheduleType::Cron,
        cron_expr: Some("  ".into()),
        timezone: None,
        run_once_at: None,
        params: serde_json::json!({}),
        concurrency: 1,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 60,
        max_retries: 0,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let err = build_create_job_model(&payload, "sig".into()).expect_err("empty cron");
    assert!(matches!(err, ChrononScheduleError::MissingCron));
    assert!(err.to_string().contains("Cron expression"), "{err}");
}

#[test]
fn backend_job_to_job_maps_enabled_manual_happy_path() {
    let mut backend = CoreJob::new("nightly", "cleanup");
    backend.enabled = true;
    backend.cron_expr = None;
    backend.current_revision = 3;
    let job = backend_job_to_job(backend);
    assert_eq!(job.name, "nightly");
    assert_eq!(job.cron, "");
    assert_eq!(job.schedule_text, "Manual");
    assert_eq!(job.status, JobStatus::Active);
    assert_eq!(job.revision, 3);
}

#[test]
fn chronon_run_status_to_ui_maps_variants_happy_path() {
    assert_eq!(
        chronon_run_status_to_ui(CoreRunStatus::Queued),
        RunStatus::Pending
    );
    assert_eq!(
        chronon_run_status_to_ui(CoreRunStatus::Success),
        RunStatus::Completed
    );
    assert_eq!(
        chronon_run_status_to_ui(CoreRunStatus::Canceled),
        RunStatus::Cancelled
    );
}

#[test]
fn apply_jobs_page_query_filters_quick_search_happy_path() {
    let mut jobs = vec![
        sample_job("alpha", "cleanup", JobStatus::Active),
        sample_job("beta", "report", JobStatus::Paused),
    ];
    let request = PageRequest {
        offset: 0,
        limit: 20,
        quick_search: Some("report".into()),
        filter: None,
        sort: None,
        cursor: None,
    };
    apply_jobs_page_query(&mut jobs, &request);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].name, "beta");
}

#[test]
fn apply_jobs_page_query_status_unknown_empty_sad() {
    let mut jobs = vec![
        sample_job("alpha", "cleanup", JobStatus::Active),
        sample_job("beta", "report", JobStatus::Paused),
    ];
    let request = PageRequest {
        offset: 0,
        limit: 20,
        quick_search: None,
        filter: Some(FilterQuery {
            logic: FilterLogicWire::And,
            items: vec![FilterRuleParam {
                field: "status".into(),
                operator: "equals".into(),
                value: DataValue::Text("disabled".into()),
            }],
        }),
        sort: None,
        cursor: None,
    };
    apply_jobs_page_query(&mut jobs, &request);
    assert_eq!(jobs.len(), 0);
}

#[test]
fn apply_runs_page_query_not_equals_status_happy_path() {
    let mut runs = vec![
        sample_run("r1", "alpha", RunStatus::Completed),
        sample_run("r2", "beta", RunStatus::Failed),
    ];
    let request = PageRequest {
        offset: 0,
        limit: 20,
        quick_search: None,
        filter: Some(FilterQuery {
            logic: FilterLogicWire::And,
            items: vec![FilterRuleParam {
                field: "status".into(),
                operator: "not_equals".into(),
                value: DataValue::Text("completed".into()),
            }],
        }),
        sort: None,
        cursor: None,
    };
    apply_runs_page_query(&mut runs, &request);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, "r2");
}

#[test]
fn apply_scripts_page_query_filters_by_description_happy_path() {
    let mut scripts = vec![
        Script {
            name: "cleanup".into(),
            signature: "cleanup()".into(),
            params: vec![],
            description: Some("nightly".into()),
            used_by: vec![],
        },
        Script {
            name: "report".into(),
            signature: "report()".into(),
            params: vec![],
            description: None,
            used_by: vec![],
        },
    ];
    let request = PageRequest {
        offset: 0,
        limit: 20,
        quick_search: Some("nightly".into()),
        filter: None,
        sort: None,
        cursor: None,
    };
    apply_scripts_page_query(&mut scripts, &request);
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].name, "cleanup");
}

#[test]
fn runs_page_needs_memory_scan_blank_quick_search_sad() {
    let request = PageRequest {
        offset: 0,
        limit: 20,
        quick_search: Some("  ".into()),
        filter: None,
        sort: None,
        cursor: None,
    };
    assert!(!runs_page_needs_memory_scan(&request));
}

#[test]
fn utc_start_of_day_is_midnight_happy_path() {
    let now = Utc.with_ymd_and_hms(2026, 3, 15, 14, 30, 45).unwrap();
    let start = utc_start_of_day(now);
    assert_eq!(start, Utc.with_ymd_and_hms(2026, 3, 15, 0, 0, 0).unwrap());
}

#[test]
fn dashboard_stats_aggregates_counts_happy_path() {
    let mut active = CoreJob::new("a", "s");
    active.enabled = true;
    let mut paused = CoreJob::new("b", "s");
    paused.enabled = false;
    let today = Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap();
    let runs = vec![
        sample_core_run(
            "r1",
            CoreRunStatus::Success,
            Utc.with_ymd_and_hms(2026, 1, 2, 1, 0, 0).unwrap(),
        ),
        sample_core_run(
            "r2",
            CoreRunStatus::Failed,
            Utc.with_ymd_and_hms(2026, 1, 2, 2, 0, 0).unwrap(),
        ),
        sample_core_run(
            "r3",
            CoreRunStatus::Running,
            Utc.with_ymd_and_hms(2026, 1, 2, 3, 0, 0).unwrap(),
        ),
        sample_core_run(
            "r-old",
            CoreRunStatus::Success,
            Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap(),
        ),
    ];
    let stats = dashboard_stats_from_jobs_and_runs(&[active, paused], &runs, today);
    // Worked (24h): r1 and r-old worked, r2 failed, r3 is still going.
    assert_eq!(stats.worked_24h_permille, Some(667));
    assert_eq!(stats.total_jobs, 2);
    assert_eq!(stats.active_jobs, 1);
    assert_eq!(stats.paused_jobs, 1);
    assert_eq!(stats.total_runs_today, 3);
    assert_eq!(stats.successful_runs_today, 1);
    assert_eq!(stats.failed_runs_today, 1);
    assert_eq!(stats.running_now, 1);
}

#[test]
fn run_bucket_granularity_switches_at_one_day_happy_path() {
    assert_eq!(run_bucket_granularity(86_400), RunBucketGranularity::Hourly);
    assert_eq!(run_bucket_granularity(86_401), RunBucketGranularity::Daily);
}

#[test]
fn align_run_bucket_hourly_floors_happy_path() {
    let ts = Utc.with_ymd_and_hms(2026, 1, 1, 10, 45, 0).unwrap();
    let aligned = align_run_bucket(ts, RunBucketGranularity::Hourly);
    assert_eq!(aligned.hour(), 10);
    assert_eq!(aligned.minute(), 0);
}

#[test]
fn run_stats_series_includes_success_and_failed_happy_path() {
    let now = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
    let runs = vec![
        sample_core_run(
            "r1",
            CoreRunStatus::Success,
            now - chrono::Duration::hours(1),
        ),
        sample_core_run(
            "r2",
            CoreRunStatus::Failed,
            now - chrono::Duration::hours(2),
        ),
    ];
    let series = run_stats_series_from_runs(&runs, now, 86_400);
    assert_eq!(series.len(), 2);
    assert_eq!(series[0].id, "successful");
    assert!(series[0].points.iter().any(|p| p.value > 0.0));
    assert!(series[1].points.iter().any(|p| p.value > 0.0));
}

#[test]
fn run_stats_series_all_outside_window_zero_success_sad() {
    let now = Utc.with_ymd_and_hms(2026, 1, 10, 12, 0, 0).unwrap();
    let runs = vec![sample_core_run(
        "r-old",
        CoreRunStatus::Success,
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
    )];
    let series = run_stats_series_from_runs(&runs, now, 86_400);
    assert!(series[0].points.iter().all(|p| p.value == 0.0));
}

#[test]
fn apply_update_payload_to_job_normalizes_null_params_happy_path() {
    let existing = CoreJob::new("old-name", "cleanup_script");
    let payload = UpdateJobRequest {
        job_name: "new-name".into(),
        cron_expr: Some("0 * * * *".into()),
        timezone: None,
        params: serde_json::Value::Null,
        enabled: false,
        pool: None,
        expected_revision: None,
        concurrency: None,
        on_busy: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let updated = apply_update_payload_to_job(existing, &payload).expect("update");
    assert_eq!(updated.job_name, "new-name");
    assert!(!updated.enabled);
    assert_eq!(updated.params_json, serde_json::json!({}));
}

#[test]
fn apply_update_payload_to_job_counts_revision_up_happy_path() {
    let mut existing = CoreJob::new("nightly", "cleanup_script");
    existing.current_revision = 3;
    let payload = UpdateJobRequest {
        job_name: "nightly".into(),
        cron_expr: Some("0 3 * * *".into()),
        timezone: None,
        params: serde_json::json!({}),
        enabled: true,
        pool: None,
        expected_revision: Some(3),
        concurrency: None,
        on_busy: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let updated = apply_update_payload_to_job(existing, &payload).expect("update");
    assert_eq!(updated.current_revision, 4);
}

fn update_payload(concurrency: Option<u32>, on_busy: Option<OnBusy>) -> UpdateJobRequest {
    UpdateJobRequest {
        job_name: "nightly".into(),
        cron_expr: Some("0 3 * * *".into()),
        timezone: None,
        params: serde_json::json!({}),
        enabled: true,
        pool: None,
        expected_revision: None,
        concurrency,
        on_busy,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    }
}

#[test]
fn apply_update_payload_sets_runs_at_once_and_on_busy_happy_path() {
    let existing = CoreJob::new("nightly", "cleanup_script");
    let payload = update_payload(Some(5), Some(OnBusy::Queue));
    let updated = apply_update_payload_to_job(existing, &payload).expect("update");
    assert_eq!(updated.concurrency, 5);
    assert_eq!(updated.on_busy, OnBusy::Queue);
}

#[test]
fn apply_update_payload_keeps_runs_at_once_when_unset_happy_path() {
    let mut existing = CoreJob::new("nightly", "cleanup_script");
    existing.concurrency = 4;
    existing.on_busy = OnBusy::QueueOne;
    let updated =
        apply_update_payload_to_job(existing, &update_payload(None, None)).expect("update");
    assert_eq!(updated.concurrency, 4);
    assert_eq!(updated.on_busy, OnBusy::QueueOne);
}

#[test]
fn apply_update_payload_clamps_runs_at_once_sad() {
    let low = apply_update_payload_to_job(
        CoreJob::new("a", "cleanup_script"),
        &update_payload(Some(0), None),
    )
    .expect("update");
    assert_eq!(low.concurrency, 1);
    let high = apply_update_payload_to_job(
        CoreJob::new("b", "cleanup_script"),
        &update_payload(Some(50), None),
    )
    .expect("update");
    assert_eq!(high.concurrency, 10);
}

#[test]
fn build_create_job_model_stores_on_busy_happy_path() {
    let payload = CreateJobRequest {
        job_name: "thumbs".into(),
        script_name: "cleanup_script".into(),
        schedule_type: CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: serde_json::json!({}),
        concurrency: 3,
        on_busy: OnBusy::Queue,
        timeout_seconds: 60,
        max_retries: 0,
        pool: None,
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let job = build_create_job_model(&payload, "sig".into()).expect("build");
    assert_eq!(job.concurrency, 3);
    assert_eq!(job.on_busy, OnBusy::Queue);
    let dto = backend_job_to_job(job);
    assert_eq!(dto.on_busy, OnBusy::Queue);
    assert!(!dto.always_queues);
}

#[test]
fn backend_job_to_job_marks_child_and_shard_jobs_always_queue_happy_path() {
    let mut child = CoreJob::new("part", "cleanup_script");
    child.schedule_kind = chronon_core::ScheduleKind::Child {
        parent_job_id: "parent".into(),
    };
    assert!(backend_job_to_job(child).always_queues);
    let mut shard = CoreJob::new("backfill", "cleanup_script");
    shard.sharding_json = Some(serde_json::json!({"ranges": 4}));
    assert!(backend_job_to_job(shard).always_queues);
}

#[test]
fn parse_runs_at_once_accepts_one_to_ten_happy_path() {
    assert_eq!(parse_runs_at_once("1"), Ok(1));
    assert_eq!(parse_runs_at_once(" 5 "), Ok(5));
    assert_eq!(parse_runs_at_once("10"), Ok(10));
}

#[test]
fn parse_runs_at_once_rejects_out_of_range_sad() {
    for text in ["0", "11", "", "-1", "two", "2.5"] {
        assert_eq!(
            parse_runs_at_once(text),
            Err("Runs at once is 1 to 10.".to_string()),
            "{text:?}"
        );
    }
}

#[test]
fn waiting_for_slot_only_for_queued_runs_at_the_limit_happy_path() {
    assert!(waiting_for_slot(true, 3, 3));
    assert!(waiting_for_slot(true, 4, 3));
    assert!(!waiting_for_slot(true, 2, 3));
    assert!(!waiting_for_slot(false, 3, 3));
}

fn run_of(job_id: &str, status: CoreRunStatus) -> CoreRun {
    let mut run = CoreRun::new("cleanup_script", Utc::now());
    run.job_id = Some(job_id.into());
    run.status = status;
    run
}

fn full_job(job_id: &str, concurrency: i32) -> CoreJob {
    let mut job = CoreJob::new(job_id, "cleanup_script");
    job.job_id = job_id.into();
    job.concurrency = concurrency;
    job
}

#[test]
fn mark_waiting_for_slot_flags_queued_runs_of_full_jobs_happy_path() {
    let jobs = vec![full_job("full", 1), full_job("roomy", 2)];
    let runs = vec![
        run_of("full", CoreRunStatus::Running),
        run_of("full", CoreRunStatus::Queued),
        run_of("roomy", CoreRunStatus::Running),
        run_of("roomy", CoreRunStatus::Queued),
    ];
    let mut rows = fold_runs(&runs, &jobs, &std::collections::HashMap::new());
    mark_waiting_for_slot(&mut rows, &runs, &jobs);
    let waiting: Vec<(&str, bool)> = rows
        .iter()
        .filter(|r| r.result == RunStatus::Pending)
        .map(|r| (r.job_id.as_str(), r.waiting_for_slot))
        .collect();
    assert!(waiting.contains(&("full", true)), "{waiting:?}");
    assert!(waiting.contains(&("roomy", false)), "{waiting:?}");
    assert!(rows
        .iter()
        .filter(|r| r.result == RunStatus::Running)
        .all(|r| !r.waiting_for_slot));
}

#[test]
fn mark_waiting_for_slot_ignores_claimed_runs_and_unknown_jobs_sad() {
    let jobs = vec![full_job("full", 1)];
    let runs = vec![
        run_of("full", CoreRunStatus::Claimed),
        run_of("gone", CoreRunStatus::Running),
        run_of("gone", CoreRunStatus::Queued),
    ];
    let mut rows = fold_runs(&runs, &jobs, &std::collections::HashMap::new());
    mark_waiting_for_slot(&mut rows, &runs, &jobs);
    assert!(rows.iter().all(|r| !r.waiting_for_slot));
    assert_eq!(active_runs(&runs, "full").count(), 1);
}

#[test]
fn busy_error_round_trips_through_server_fn_text_happy_path() {
    let since = Utc.with_ymd_and_hms(2026, 12, 1, 9, 30, 0).unwrap();
    let text = format!(
        "error running server function: {}",
        busy_error_text(3, Some(since))
    );
    assert_eq!(parse_busy_error(&text), Some((3, Some(since.to_rfc3339()))));
}

#[test]
fn parse_busy_error_rejects_other_text_sad() {
    assert_eq!(parse_busy_error("Failed to run job: storage"), None);
    assert_eq!(parse_busy_error("job_busy::x::"), None);
}

#[test]
fn job_status_serde_roundtrip_happy_path() {
    let status = JobStatus::Active;
    let json = serde_json::to_string(&status).expect("serialize");
    assert_eq!(json, "\"active\"");
    let back: JobStatus = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, JobStatus::Active);
}

/// Same guard `run_job_now` uses: System-shaped `actor_json` must fail closed.
#[test]
fn validate_external_job_actor_json_rejects_system_for_run_now_sad() {
    let system = serde_json::json!({"System": {"operation": "platform_ttl"}});
    let err = chronon_coordinator::validate_external_job_actor_json(&system).unwrap_err();
    assert!(
        err.to_string().contains("System"),
        "expected System refuse message, got: {err}"
    );
}

#[test]
fn validate_external_job_actor_json_allows_user_actor_happy() {
    let user = serde_json::json!({"User": {"user_id": "user:alice"}});
    chronon_coordinator::validate_external_job_actor_json(&user).expect("user actor ok");
    let service = serde_json::json!({"Service": {"name": "chronon_api"}});
    chronon_coordinator::validate_external_job_actor_json(&service).expect("service actor ok");
}

fn pion_pools() -> Vec<ChrononPoolPickRow> {
    let mut rows = default_chronon_pool_rows();
    rows.push(ChrononPoolPickRow {
        id: "chronon-mve-a".into(),
        label: "chronon-mve-a".into(),
        detail: "Chronon workers on the MVE cell".into(),
    });
    rows
}

#[test]
fn resolve_job_pool_accepts_offered_and_default_happy_path() {
    let offered = pion_pools();
    assert_eq!(
        resolve_job_pool(Some(" chronon-mve-a "), None, &offered),
        Ok(Some("chronon-mve-a".into()))
    );
    assert_eq!(
        resolve_job_pool(None, Some("chronon-mve-a"), &offered),
        Ok(None)
    );
    assert_eq!(
        resolve_job_pool(Some(DEFAULT_POOL), None, &[]),
        Ok(Some(DEFAULT_POOL.into())),
        "default pool passes even when the host lists nothing"
    );
}

#[test]
fn reject_unknown_pool_id() {
    let offered = pion_pools();
    for pool in ["chronon-mve-b", "boson-mve-a", "GENERAL"] {
        let err = resolve_job_pool(Some(pool), None, &offered).expect_err(pool);
        assert_eq!(err.pool, pool);
        assert!(err.to_string().contains("not offered"), "{err}");
    }
}

#[test]
fn resolve_job_pool_keeps_retired_current_pool_sad() {
    assert_eq!(
        resolve_job_pool(Some("retired"), Some("retired"), &pion_pools()),
        Ok(Some("retired".into()))
    );
}

#[test]
fn build_create_job_model_stores_pool_happy_path() {
    let payload = CreateJobRequest {
        job_name: "pooled".into(),
        script_name: "cleanup_script".into(),
        schedule_type: CreateJobScheduleType::Manual,
        cron_expr: None,
        timezone: None,
        run_once_at: None,
        params: serde_json::json!({}),
        concurrency: 1,
        on_busy: crate::OnBusy::Skip,
        timeout_seconds: 60,
        max_retries: 0,
        pool: Some(" chronon-mve-a ".into()),
        owned_by: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let job = build_create_job_model(&payload, "sig".into()).expect("build");
    assert_eq!(job.pool.as_deref(), Some("chronon-mve-a"));
    assert_eq!(
        backend_job_to_job(job).pool.as_deref(),
        Some("chronon-mve-a")
    );
}

#[test]
fn apply_update_payload_blank_pool_resets_to_default_sad() {
    let mut existing = chronon_core::Job::new("pooled", "cleanup_script");
    existing.pool = Some("chronon-mve-a".into());
    let payload = UpdateJobRequest {
        job_name: "pooled".into(),
        cron_expr: None,
        timezone: None,
        params: serde_json::json!({}),
        enabled: true,
        pool: Some("   ".into()),
        expected_revision: None,
        concurrency: None,
        on_busy: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let updated = apply_update_payload_to_job(existing, &payload).expect("update");
    assert_eq!(updated.pool, None);
    assert_eq!(effective_job_pool(updated.pool.as_deref()), DEFAULT_POOL);
}

#[test]
fn apply_update_payload_omitted_pool_keeps_stored_happy_path() {
    let mut existing = chronon_core::Job::new("pooled", "cleanup_script");
    existing.pool = Some("chronon-mve-a".into());
    let payload = UpdateJobRequest {
        job_name: "renamed".into(),
        cron_expr: None,
        timezone: None,
        params: serde_json::json!({}),
        enabled: true,
        pool: None,
        expected_revision: None,
        concurrency: None,
        on_busy: None,
        parent_job_id: None,
        child_policy: None,
        sharding: None,
    };
    let updated = apply_update_payload_to_job(existing, &payload).expect("update");
    assert_eq!(updated.pool.as_deref(), Some("chronon-mve-a"));
}

fn owned(name: &str, yours: bool) -> Job {
    let mut job = sample_job(name, "cleanup", JobStatus::Active);
    job.yours = yours;
    job
}

fn page_request(offset: u32, limit: u32) -> PageRequest {
    PageRequest {
        offset,
        limit,
        quick_search: None,
        filter: None,
        sort: None,
        cursor: None,
    }
}

fn names(jobs: &[Job]) -> Vec<&str> {
    jobs.iter().map(|j| j.name.as_str()).collect()
}

#[test]
fn order_jobs_for_puts_yours_first_then_by_name_happy_path() {
    let mut jobs = vec![
        owned("delta", false),
        owned("charlie", true),
        owned("alpha", false),
        owned("bravo", true),
    ];
    order_jobs_for(&mut jobs, JobsShow::YoursFirst);
    assert_eq!(names(&jobs), ["bravo", "charlie", "alpha", "delta"]);
}

#[test]
fn order_jobs_for_only_yours_hides_other_teams_jobs() {
    let mut jobs = vec![owned("alpha", false), owned("bravo", true)];
    order_jobs_for(&mut jobs, JobsShow::OnlyYours);
    assert_eq!(names(&jobs), ["bravo"]);
}

#[test]
fn order_jobs_for_everyone_is_by_name() {
    let mut jobs = vec![owned("bravo", true), owned("alpha", false)];
    order_jobs_for(&mut jobs, JobsShow::Everyone);
    assert_eq!(names(&jobs), ["alpha", "bravo"]);
}

#[test]
fn order_jobs_for_owning_nothing_keeps_name_order_sad() {
    let mut jobs = vec![owned("bravo", false), owned("alpha", false)];
    order_jobs_for(&mut jobs, JobsShow::YoursFirst);
    assert_eq!(names(&jobs), ["alpha", "bravo"]);
    order_jobs_for(&mut jobs, JobsShow::OnlyYours);
    assert_eq!(names(&jobs), Vec::<&str>::new());
}

#[test]
fn jobs_page_keeps_yours_first_across_pages() {
    let jobs = vec![
        owned("alpha", false),
        owned("bravo", true),
        owned("charlie", false),
        owned("delta", true),
        owned("echo", false),
    ];
    let first = jobs_page(jobs.clone(), &page_request(0, 2), JobsShow::YoursFirst);
    assert_eq!(names(&first.items), ["bravo", "delta"]);
    assert!(first.has_more);
    assert_eq!(first.total_count, Some(5));
    let second = jobs_page(jobs.clone(), &page_request(2, 2), JobsShow::YoursFirst);
    assert_eq!(names(&second.items), ["alpha", "charlie"]);
    assert_eq!(second.total_count, None);
    let last = jobs_page(jobs, &page_request(4, 2), JobsShow::YoursFirst);
    assert_eq!(names(&last.items), ["echo"]);
    assert!(!last.has_more);
}

#[test]
fn jobs_page_only_yours_counts_only_theirs() {
    let jobs = vec![
        owned("alpha", false),
        owned("bravo", true),
        owned("delta", true),
    ];
    let page = jobs_page(jobs, &page_request(0, 20), JobsShow::OnlyYours);
    assert_eq!(names(&page.items), ["bravo", "delta"]);
    assert_eq!(page.total_count, Some(2));
}

#[test]
fn jobs_show_round_trips_query_values() {
    for show in JobsShow::ALL {
        assert_eq!(JobsShow::from_query(show.query_value()), show);
    }
    assert_eq!(JobsShow::from_query("bogus"), JobsShow::YoursFirst);
}
