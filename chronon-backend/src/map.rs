//! DTO mappers and pure aggregates backing Chronon job/run server fns.

use chronon_core::{Job as CoreJob, Run as CoreRun, RunStatus as CoreRunStatus, ScheduleKind};

use crate::access::run_refusal;
use crate::schedule::{actor_label, is_system_actor, schedule_text_for_job};
use crate::types::{Job, JobStatus, RecentRun, Run, RunStatus, ScriptParam};

/// Maps a core Chronon job onto the UI-facing job DTO.
#[must_use]
pub fn backend_job_to_job(j: CoreJob) -> Job {
    let schedule_text = schedule_text_for_job(&j);
    let owner_label = actor_label(&j.actor_json);
    let system_owned = is_system_actor(&j.actor_json);
    let retry_u64 = |key: &str| {
        j.retry_policy_json
            .get(key)
            .and_then(serde_json::Value::as_u64)
    };
    let retry_max_attempts = retry_u64("max_attempts")
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    let retry_base_delay_ms = retry_u64("base_delay_ms").unwrap_or(0);
    let concurrency = u32::try_from(j.concurrency).unwrap_or(1);
    let timeout_ms = j.timeout_ms.and_then(|t| u64::try_from(t).ok());
    let always_queues =
        matches!(j.schedule_kind, ScheduleKind::Child { .. }) || j.sharding_json.is_some();
    let on_busy = j.on_busy;
    let (parent_job_id, child_policy) = match &j.schedule_kind {
        ScheduleKind::Child { parent_job_id } => {
            (Some(parent_job_id.clone()), Some(j.child_policy()))
        }
        _ => (None, None),
    };
    let sharding = j.sharding().ok().flatten();
    Job {
        id: j.job_id,
        name: j.job_name,
        script_name: j.script_name,
        cron: j.cron_expr.unwrap_or_default(),
        status: if j.enabled {
            JobStatus::Active
        } else {
            JobStatus::Paused
        },
        revision: u32::try_from(j.current_revision).unwrap_or(u32::MAX),
        // Filled from the job's runs by `fill_last_run`.
        last_run_at: None,
        last_run_status: None,
        next_run_at: j.next_run_at.map(|dt| dt.to_rfc3339()),
        timezone: j.timezone,
        params: j.params_json,
        pool: j.pool,
        schedule_text,
        last_run_attempts: None,
        owner_label,
        system_owned,
        your_access: String::new(),
        concurrency,
        on_busy,
        always_queues,
        timeout_ms,
        retry_max_attempts,
        retry_base_delay_ms,
        yours: false,
        owner_team: String::new(),
        parent_job_id,
        child_policy,
        sharding,
    }
}

/// Fills `last_run_at` and `last_run_status` from the job's newest run, retries folded in.
///
/// `runs` may hold other jobs' runs; only this job's are read.
pub fn fill_last_run(job: &mut Job, runs: &[CoreRun]) {
    let own: Vec<CoreRun> = runs
        .iter()
        .filter(|r| r.job_id.as_deref() == Some(job.id.as_str()))
        .cloned()
        .collect();
    if let Some((at, status)) = crate::runs::last_run_of(&own) {
        job.last_run_at = Some(at);
        job.last_run_status = Some(status);
    }
}

/// Maps a core run status onto the UI wire enum.
#[must_use]
pub const fn chronon_run_status_to_ui(s: CoreRunStatus) -> RunStatus {
    match s {
        CoreRunStatus::Queued | CoreRunStatus::Claimed => RunStatus::Pending,
        CoreRunStatus::Running => RunStatus::Running,
        CoreRunStatus::Success => RunStatus::Completed,
        CoreRunStatus::Failed | CoreRunStatus::Timeout => RunStatus::Failed,
        CoreRunStatus::Canceled => RunStatus::Cancelled,
    }
}

/// The UI status of one stored run: a failed run that was refused when it started reads as
/// [`RunStatus::Refused`].
#[must_use]
pub fn run_status_of(run: &CoreRun) -> RunStatus {
    if run_refusal(run).is_some() {
        RunStatus::Refused
    } else {
        chronon_run_status_to_ui(run.status)
    }
}

fn duration_ms_u64(duration_ms: Option<i64>) -> Option<u64> {
    duration_ms.and_then(|d| u64::try_from(d).ok())
}

/// Maps a core run onto the UI-facing run DTO with a resolved job name.
#[must_use]
pub fn model_run_to_app_run(m: CoreRun, job_name: String) -> Run {
    let status = run_status_of(&m);
    Run {
        id: m.run_id,
        job_id: m.job_id.unwrap_or_default(),
        job_name,
        status,
        started_at: m
            .started_at
            .map_or_else(|| m.scheduled_for.to_rfc3339(), |t| t.to_rfc3339()),
        finished_at: m.finished_at.map(|t| t.to_rfc3339()),
        duration_ms: duration_ms_u64(m.duration_ms),
        logs: m.stdout_text,
        stderr: m.stderr_text,
        error_message: m
            .error_json
            .as_ref()
            .and_then(|v| v.get("message").and_then(|x| x.as_str()).map(String::from)),
        parent_run_id: m.parent_run_id,
    }
}

/// Maps a core run onto a dashboard recent-run row.
#[must_use]
pub fn recent_run_from_model(m: &CoreRun, job_name: String) -> RecentRun {
    RecentRun {
        id: m.run_id.clone(),
        job_name,
        status: run_status_of(m),
        started_at: m
            .started_at
            .map_or_else(|| m.scheduled_for.to_rfc3339(), |dt| dt.to_rfc3339()),
        duration_ms: duration_ms_u64(m.duration_ms),
    }
}

/// Ensures request params are always persisted as a JSON object, never null.
#[must_use]
pub fn normalized_params(params: serde_json::Value) -> serde_json::Value {
    if params.is_null() {
        serde_json::json!({})
    } else {
        params
    }
}

/// Parses script signature JSON into displayable script parameter metadata.
#[must_use]
pub fn parse_script_params(signature_json: &str) -> Vec<ScriptParam> {
    serde_json::from_str::<serde_json::Value>(signature_json)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .map(|obj| {
            obj.iter()
                .map(|(name, value)| {
                    // `"u32"`, or `{"type": "u32", "bind": "child.index"}` for a `#[bind]`
                    // parameter.
                    let (type_value, bind) = match value {
                        serde_json::Value::Object(o) => (
                            o.get("type").cloned().unwrap_or_default(),
                            o.get("bind")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string),
                        ),
                        other => (other.clone(), None),
                    };
                    let param_type = match type_value {
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Number(n) => n.to_string(),
                        other => other.to_string().trim_matches('"').to_string(),
                    };
                    ScriptParam {
                        name: name.clone(),
                        param_type,
                        default: None,
                        required: true,
                        bind,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Lowercase label for a UI job status (`DataTable` filters).
#[must_use]
pub const fn job_status_label(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Active => "active",
        JobStatus::Paused => "paused",
        JobStatus::Disabled => "disabled",
    }
}

/// Lowercase label for a UI run status (`DataTable` filters).
#[must_use]
pub const fn run_status_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Pending => "pending",
        RunStatus::Running => "running",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
        RunStatus::Refused => "refused",
    }
}
