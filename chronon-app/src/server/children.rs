//! Child jobs: the parents a child job form offers, a parent run's child sets, one set's
//! children, and the child facts on a child run's detail.
//!
//! Every read runs as the session actor. A parent run's sets need View on the parent's job;
//! a set's children also need View on the child job, whose parameters they show.

use leptos::prelude::*;
use orbital_paging::{Page, PageRequest};

use super::{ChildFilter, ChildRunRow, ChildSetSummary, ParentJobOption};

#[cfg(feature = "ssr")]
use super::access::can_on;
#[cfg(feature = "ssr")]
use super::ssr_utils::require_session;
#[cfg(feature = "ssr")]
use chronon_coordinator::models::{ChildSet, Job as CoreJob, Run as CoreRun};
#[cfg(feature = "ssr")]
use chronon_coordinator::{ChrononCoordinatorBackend, ScheduleKind};

/// Most runs read from one set: every attempt of every child.
#[cfg(feature = "ssr")]
const SET_RUNS_SCAN_CAP: usize = 20_000;

/// Text of the error a coordinator backend without child-set listings returns.
#[cfg(feature = "ssr")]
const NOT_SUPPORTED: &str = "is not supported by this coordinator backend";

/// A run's child sets. A backend that can't list sets has none to show.
#[cfg(feature = "ssr")]
pub(super) async fn child_sets_of(
    backend: &dyn ChrononCoordinatorBackend,
    run_id: &str,
) -> Result<Vec<ChildSet>, ServerFnError> {
    match backend.list_child_sets(run_id).await {
        Ok(sets) => Ok(sets),
        Err(e) if e.to_string().contains(NOT_SUPPORTED) => Ok(Vec::new()),
        Err(e) => Err(ServerFnError::new(format!(
            "Failed to list child sets: {}",
            e
        ))),
    }
}

/// Every attempt of every child in a set.
#[cfg(feature = "ssr")]
async fn set_runs(
    backend: &dyn ChrononCoordinatorBackend,
    set_id: &str,
) -> Result<Vec<CoreRun>, ServerFnError> {
    match backend.list_set_runs(set_id, 0, SET_RUNS_SCAN_CAP).await {
        Ok(runs) => Ok(runs),
        Err(e) if e.to_string().contains(NOT_SUPPORTED) => Ok(Vec::new()),
        Err(e) => Err(ServerFnError::new(format!(
            "Failed to list children: {}",
            e
        ))),
    }
}

/// The job a child job's policy runs after each set, and its run for `parent_run_id`.
#[cfg(feature = "ssr")]
async fn then_for(
    backend: &dyn ChrononCoordinatorBackend,
    child_job: Option<&CoreJob>,
    parent_run_id: &str,
) -> (Option<CoreJob>, Option<CoreRun>) {
    let Some(then_id) = child_job.and_then(|j| j.child_policy().then) else {
        return (None, None);
    };
    let Some(then_job) = backend.get_job(&then_id).await else {
        return (None, None);
    };
    let run = backend
        .list_runs(Some(&then_job.job_id), None, 0, 500)
        .await
        .ok()
        .and_then(|runs| {
            runs.into_iter()
                .filter(|r| r.parent_run_id.as_deref() == Some(parent_run_id))
                .min_by_key(|r| r.attempt)
        });
    (Some(then_job), run)
}

/// `job`, with its name swapped for `label` when the reader can't view it.
#[cfg(feature = "ssr")]
async fn named_if_viewable(mut job: CoreJob, label: &str) -> CoreJob {
    if !can_on(&job, "View").await {
        job.job_name = label.to_string();
    }
    job
}

/// The child sets a parent run spawned, each counted for the Children card, oldest first.
///
/// Needs View on the parent run's job. A run that spawned nothing has no sets.
#[uf_product_macros::server]
pub async fn list_child_sets(
    /// Run id of the parent run.
    run_id: String,
) -> Result<Vec<ChildSetSummary>, ServerFnError> {
    chronon_backend::validate_run_id(&run_id).map_err(|e| ServerFnError::new(e.to_string()))?;
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let Some(run) = backend
        .get_run(&run_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get run: {}", e)))?
    else {
        return Ok(Vec::new());
    };
    super::runs::require_run_view(backend, &run).await?;
    let mut out = Vec::new();
    for set in child_sets_of(backend, &run_id).await? {
        let child_job = match backend.get_job(&set.child_job_id).await {
            Some(job) => Some(named_if_viewable(job, "Child job").await),
            None => None,
        };
        let runs = set_runs(backend, &set.set_id).await?;
        let rows = chronon_backend::fold_set_runs(&runs, set.count, child_job.as_ref());
        let (then_job, then_run) = match then_for(backend, child_job.as_ref(), &run_id).await {
            // A Then job the reader can't view keeps its run's status to itself.
            (Some(job), run) if can_on(&job, "View").await => (Some(job), run),
            (Some(mut job), _) => {
                job.job_name = "Then job".to_string();
                (Some(job), None)
            }
            (None, _) => (None, None),
        };
        out.push(chronon_backend::summarize_child_set(
            &set,
            &rows,
            child_job.as_ref(),
            then_job.as_ref(),
            then_run.as_ref(),
        ));
    }
    Ok(out)
}

/// One page of a child set's children (one row per child, its latest attempt), narrowed to
/// `filter`.
///
/// Needs View on the parent run's job and on the child job.
#[uf_product_macros::server]
pub async fn list_set_runs(
    /// The set's id.
    set_id: String,
    /// Which children to show.
    filter: ChildFilter,
    /// `DataTable` paging request.
    request: PageRequest,
) -> Result<Page<ChildRunRow>, ServerFnError> {
    chronon_backend::validate_run_id(&set_id).map_err(|e| ServerFnError::new(e.to_string()))?;
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let runs = set_runs(backend, &set_id).await?;
    let Some(first) = runs.first() else {
        return Ok(Page::from_oversized(Vec::new(), request.limit, Some(0)));
    };
    // The set's parent run decides who may see it.
    let parent_run_id = first.parent_run_id.clone().unwrap_or_default();
    let parent = backend
        .get_run(&parent_run_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get run: {}", e)))?
        .ok_or_else(|| ServerFnError::new("This set's parent run is gone"))?;
    super::runs::require_run_view(backend, &parent).await?;
    let child_job = super::runs::require_run_view(backend, first).await?;
    let count = child_sets_of(backend, &parent_run_id)
        .await?
        .into_iter()
        .find(|s| s.set_id == set_id)
        .map_or_else(
            || u32::try_from(runs.len()).unwrap_or(u32::MAX),
            |s| s.count,
        );
    let mut rows = chronon_backend::fold_set_runs(&runs, count, child_job.as_ref());
    chronon_backend::filter_child_rows(&mut rows, filter);
    let total = Some(rows.len() as u64);
    let sliced: Vec<ChildRunRow> = rows
        .into_iter()
        .skip(request.offset as usize)
        .take((request.limit + 1) as usize)
        .collect();
    Ok(Page::from_oversized(sliced, request.limit, total))
}

/// The jobs a child job may name as its parent: every job the reader can view, except
/// `exclude` (the job being edited). Each comes with its newest run for the form's hints.
#[uf_product_macros::server]
pub async fn parent_job_options(
    /// Job to leave out, such as the one being edited.
    exclude: Option<String>,
) -> Result<Vec<ParentJobOption>, ServerFnError> {
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let mut jobs = backend.list_jobs().await;
    jobs.retain(|j| exclude.as_deref() != Some(j.job_id.as_str()));
    jobs.sort_by(|a, b| a.job_name.cmp(&b.job_name));
    let mut out = Vec::new();
    for job in jobs {
        // Children run as the parent run's actor by default, so only a job the reader may
        // edit, and not a Platform System job, can be a parent.
        if chronon_coordinator::validate_external_job_actor_json(&job.actor_json).is_err()
            || !can_on(&job, "Edit").await
        {
            continue;
        }
        let last_run = newest_top_run(backend, &job.job_id).await;
        let mut sample = None;
        let mut spawned_line = None;
        if let Some(run) = last_run {
            let count = child_sets_of(backend, &run.run_id)
                .await
                .unwrap_or_default()
                .last()
                .map(|s| s.count);
            spawned_line = count.map(|n| format!("Its last run spawned {n}."));
            sample = Some(chronon_backend::ParentRunSample {
                run_values: run.run_values_json.clone(),
                params: run.params_json.clone(),
                outputs: run.outputs_json.clone(),
                child_count: count,
            });
        }
        out.push(ParentJobOption {
            job_id: job.job_id.clone(),
            job_name: job.job_name.clone(),
            schedule_text: schedule_text_with_parent(backend, &job).await,
            spawned_line,
            on_demand: matches!(
                job.schedule_kind,
                ScheduleKind::Manual | ScheduleKind::Child { .. }
            ),
            last_run: sample,
        });
    }
    Ok(out)
}

/// The job's newest first attempt (not a retry, not a child of another run).
#[cfg(feature = "ssr")]
async fn newest_top_run(backend: &dyn ChrononCoordinatorBackend, job_id: &str) -> Option<CoreRun> {
    backend
        .list_runs(Some(job_id), None, 0, 500)
        .await
        .ok()?
        .into_iter()
        .filter(|r| r.attempt <= 1)
        .max_by_key(|r| r.started_at.unwrap_or(r.scheduled_for))
}

/// The job's schedule in words; a job a parent spawns names its parent.
#[cfg(feature = "ssr")]
pub(super) async fn schedule_text_with_parent(
    backend: &dyn ChrononCoordinatorBackend,
    job: &CoreJob,
) -> String {
    if let ScheduleKind::Child { parent_job_id } = &job.schedule_kind {
        if let Some(parent) = backend.get_job(parent_job_id).await {
            if can_on(&parent, "View").await {
                return chronon_backend::child_schedule_text(&parent.job_name);
            }
            return chronon_backend::CHILD_SCHEDULE_TEXT.to_string();
        }
    }
    chronon_backend::schedule_text_for_job(job)
}

/// The child facts for a run's detail: which child of which parent run, who it runs as, each
/// parameter with its run value, its run values and its outputs. Also whether the run's job is
/// some job's parent.
#[cfg(feature = "ssr")]
pub(super) async fn fill_child_detail(
    backend: &dyn ChrononCoordinatorBackend,
    run: &CoreRun,
    job: Option<&CoreJob>,
    detail: &mut chronon_backend::RunDetail,
) -> Result<(), ServerFnError> {
    detail.outputs = chronon_backend::output_rows(&run.outputs_json);
    detail.runs_as = chronon_backend::actor_label(&run.actor_json);
    if let Some(job) = job {
        detail.is_parent = backend.list_jobs().await.iter().any(|j| {
            matches!(&j.schedule_kind, ScheduleKind::Child { parent_job_id } if *parent_job_id == job.job_id)
        });
    }
    let (Some(set_id), Some(parent_run_id)) =
        (run.child_set_id.as_deref(), run.parent_run_id.as_deref())
    else {
        return Ok(());
    };
    let parent = backend
        .get_run(parent_run_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get run: {}", e)))?;
    // The parent's job name and run title show only to a reader who can view that job.
    let parent_job = match parent.as_ref().and_then(|p| p.job_id.as_deref()) {
        Some(id) => match backend.get_job(id).await {
            Some(job) if can_on(&job, "View").await => Some(job),
            _ => None,
        },
        None => None,
    };
    let (number, mut count) = chronon_backend::child_place(run).unwrap_or((1, 1));
    if let Some(set) = child_sets_of(backend, parent_run_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|s| s.set_id == set_id)
    {
        count = set.count;
    }
    let now = chrono::Utc::now();
    detail.child_of = Some(chronon_backend::ChildOf {
        parent_job_id: parent_job
            .as_ref()
            .map(|j| j.job_id.clone())
            .unwrap_or_default(),
        parent_job_name: parent_job
            .as_ref()
            .map_or_else(|| "Parent job".to_string(), |j| j.job_name.clone()),
        parent_run_id: parent_run_id.to_string(),
        parent_run_title: parent
            .as_ref()
            .filter(|_| parent_job.is_some())
            .map_or_else(
                || "Parent run".to_string(),
                |p| chronon_backend::run_title(p.started_at.unwrap_or(p.scheduled_for), now),
            ),
        number,
        count,
        set_id: set_id.to_string(),
    });
    let policy = job.map(CoreJob::child_policy).unwrap_or_default();
    detail.runs_as = chronon_backend::child_runs_as(&policy, &run.actor_json);
    detail.param_rows = chronon_backend::param_rows(job.map(|j| &j.params_json), &run.params_json);
    detail.run_values = chronon_backend::run_value_rows(&run.run_values_json);
    Ok(())
}
