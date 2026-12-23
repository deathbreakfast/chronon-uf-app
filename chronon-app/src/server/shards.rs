//! Sharded runs: progress, the shard table, Pause and Resume, and the cursor fields a new
//! sharded job can walk.
//!
//! Every function takes the sharded run's id (the shard set's parent) and checks access on
//! its job as the session actor: View to read, Edit to pause or resume, the same as the job's
//! own Pause and Resume.

use leptos::prelude::*;
use orbital_paging::{Page, PageRequest};

use super::{CursorFieldOption, ShardRow, ShardSetView};

#[cfg(feature = "ssr")]
use super::access::{can_on, require_job};
#[cfg(feature = "ssr")]
use super::ssr_utils::{require_email_verified, require_session};
#[cfg(feature = "ssr")]
use chronon_coordinator::ChrononCoordinatorBackend;

/// Most shard runs (retries included) read for one set.
#[cfg(feature = "ssr")]
const SHARD_RUNS_SCAN_CAP: usize = 5000;

/// Shard runs read per keyset page while scanning a set.
#[cfg(feature = "ssr")]
const SHARD_RUNS_CHUNK: usize = 500;

/// The sharded run `run_id`'s set and job, after checking `action` on the job. `None` when
/// the run isn't the parent of a shard set (a plain run, or one shard of a set).
#[cfg(feature = "ssr")]
async fn parent_set(
    backend: &dyn ChrononCoordinatorBackend,
    run_id: &str,
    action: &str,
) -> Result<
    Option<(
        chronon_coordinator::ShardSetSummary,
        chronon_coordinator::models::Job,
    )>,
    ServerFnError,
> {
    chronon_backend::validate_run_id(run_id).map_err(|e| ServerFnError::new(e.to_string()))?;
    let Some(summary) = backend
        .get_shard_set(run_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to load shards: {e}")))?
    else {
        return Ok(None);
    };
    if summary.set.parent_run_id != run_id {
        return Ok(None);
    }
    let job = backend
        .get_job(&summary.set.job_id)
        .await
        .ok_or_else(|| ServerFnError::new(format!("Job {} not found", summary.set.job_id)))?;
    require_job(&job, action).await?;
    Ok(Some((summary, job)))
}

/// Every run of shard set `set_id`, retries included, up to [`SHARD_RUNS_SCAN_CAP`].
#[cfg(feature = "ssr")]
pub(super) async fn set_runs(
    backend: &dyn ChrononCoordinatorBackend,
    set_id: &str,
) -> Result<Vec<chronon_coordinator::Run>, ServerFnError> {
    let mut runs: Vec<chronon_coordinator::Run> = Vec::new();
    let mut after: Option<chronon_coordinator::RunKey> = None;
    while runs.len() < SHARD_RUNS_SCAN_CAP {
        let page = backend
            .list_shard_runs(set_id, after.as_ref(), SHARD_RUNS_CHUNK)
            .await
            .map_err(|e| ServerFnError::new(format!("Failed to load shards: {e}")))?;
        let fetched = page.len();
        after = page.last().map(|r| chronon_coordinator::RunKey {
            scheduled_for: r.scheduled_for,
            run_id: r.run_id.clone(),
        });
        runs.extend(page);
        if fetched < SHARD_RUNS_CHUNK {
            break;
        }
    }
    Ok(runs)
}

/// Progress of the sharded run `run_id`: counts, the furthest checkpoint, the cursor line, and
/// where a failed shard got to when it paused the set. `None` when the run isn't sharded.
/// Needs View on the job.
#[uf_product_macros::server]
pub async fn get_shard_set(
    /// The sharded run's id.
    run_id: String,
) -> Result<Option<ShardSetView>, ServerFnError> {
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let Some((summary, job)) = parent_set(backend, &run_id, "View").await? else {
        return Ok(None);
    };
    let runs = set_runs(backend, &summary.set.set_id).await?;
    let rows = chronon_backend::fold_shard_runs(&runs, &summary.set);
    let can_pause = can_on(&job, "Edit").await;
    Ok(Some(chronon_backend::shard_set_view(
        &summary,
        Some(&job),
        &rows,
        can_pause,
    )))
}

/// One page of the sharded run `run_id`'s shards, one row per shard (its latest attempt),
/// failed shards first. Needs View on the job.
#[uf_product_macros::server]
pub async fn list_shard_runs(
    /// The sharded run's id.
    run_id: String,
    /// Offset and page size.
    request: PageRequest,
) -> Result<Page<ShardRow>, ServerFnError> {
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let Some((summary, _job)) = parent_set(backend, &run_id, "View").await? else {
        return Ok(Page::from_oversized(Vec::new(), request.limit, Some(0)));
    };
    let runs = set_runs(backend, &summary.set.set_id).await?;
    let rows = chronon_backend::fold_shard_runs(&runs, &summary.set);
    let total_count = Some(rows.len() as u64);
    let sliced: Vec<ShardRow> = rows
        .into_iter()
        .skip(request.offset as usize)
        .take((request.limit + 1) as usize)
        .collect();
    Ok(Page::from_oversized(sliced, request.limit, total_count))
}

/// Pause the sharded run `run_id`: running shards finish and no new range is handed out.
/// Needs Edit on the job.
#[uf_product_macros::server]
pub async fn pause_set(
    /// The sharded run's id.
    run_id: String,
) -> Result<(), ServerFnError> {
    set_paused(run_id, true).await
}

/// Resume the sharded run `run_id`: failed shards queue again from their last checkpoint
/// and ranges are handed out as slots free up. Needs Edit on the job.
#[uf_product_macros::server]
pub async fn resume_set(
    /// The sharded run's id.
    run_id: String,
) -> Result<(), ServerFnError> {
    set_paused(run_id, false).await
}

#[cfg(feature = "ssr")]
async fn set_paused(run_id: String, paused: bool) -> Result<(), ServerFnError> {
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    require_email_verified().await?;
    let backend = super::ssr_utils::chronon_backend()?;
    let backend = backend.as_ref();
    let (summary, _job) = parent_set(backend, &run_id, "Edit")
        .await?
        .ok_or_else(|| ServerFnError::new(format!("Run {run_id} isn't a sharded run")))?;
    let result = if paused {
        backend.pause_set(&summary.set.set_id).await
    } else {
        backend.resume_set(&summary.set.set_id).await
    };
    let verb = if paused { "pause" } else { "resume" };
    result.map_err(|e| ServerFnError::new(format!("Failed to {verb} the shards: {e}")))
}

/// The cursor fields this host registered for sharded jobs, with whether each is indexed and
/// what it holds today, for the Cursor field picker.
#[uf_product_macros::server]
pub async fn list_cursor_sources() -> Result<Vec<CursorFieldOption>, ServerFnError> {
    let ctx = higgs::Higgs::from_request().await?;
    require_session(&ctx)?;
    let backend = super::ssr_utils::chronon_backend()?;
    let fields = backend
        .list_cursor_fields()
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to list cursor fields: {e}")))?;
    Ok(fields
        .iter()
        .map(chronon_backend::cursor_field_option)
        .collect())
}
