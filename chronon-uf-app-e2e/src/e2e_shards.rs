//! Sharded jobs in the lab: the cursor fields the host offers, shard sets kept beside the
//! lab coordinator's runs, and the seeded sharded runs the shards specs open.
//!
//! Media's `backfill-photo-hashes` walks `Photo.id` in shards of 5,000 values; the lab says
//! `Photo.id` runs from 1 to 600,000, so a walk is about 120 shards. `Photo.uploaded_at` is
//! registered but not indexed, so a job over it is refused.

use std::sync::{Arc, LazyLock};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use chronon_coordinator::{ChrononCoordinatorBackend, Job, Run, RunKey, ScheduleKind};
use chronon_core::{
    ChrononError, Cursor, CursorOrder, CursorSource, CursorSources, OnShardFailure, Result,
    RunStatus, RunTrigger, RunValues, ShardSet, ShardSetSummary, ShardValues, Sharding,
};
use serde_json::{json, Value};
use valence::Valence;

use super::LocalBackend;

/// Indexed cursor field the lab offers.
pub const PHOTO_ID: &str = "Photo.id";
/// Registered but not indexed: saving a sharded job over it fails.
pub const PHOTO_UPLOADED_AT: &str = "Photo.uploaded_at";
/// Rows per shard of the seeded jobs.
const ROWS: u32 = 5_000;
/// Last `Photo.id` value the lab reports.
const LAST_ID: i64 = 600_000;
/// Shard set whose reads always fail, for the Shards card's load error.
pub const BROKEN_SET_ID: &str = "e2e-shards-broken-set";

struct LabPhotos;

#[async_trait]
impl CursorSource for LabPhotos {
    async fn bounds(&self, field: &str) -> Result<Option<(Value, Value)>> {
        Ok(match field {
            PHOTO_ID => Some((json!(1), json!(LAST_ID))),
            _ => Some((json!(1_700_000_000), json!(1_765_000_000))),
        })
    }

    fn is_indexed(&self, field: &str) -> bool {
        field == PHOTO_ID
    }
}

/// The cursor fields the lab host registers.
pub static LAB_CURSORS: LazyLock<CursorSources> = LazyLock::new(|| {
    let mut sources = CursorSources::new();
    let photos: Arc<dyn CursorSource> = Arc::new(LabPhotos);
    sources.insert(PHOTO_ID, Arc::clone(&photos));
    sources.insert(PHOTO_UPLOADED_AT, photos);
    sources
});

fn broken() -> ChrononError {
    ChrononError::Internal("shard store unavailable (lab)".into())
}

/// Zero-based shard index of a shard run.
fn shard_index(run: &Run) -> Option<u32> {
    run.child_index.and_then(|i| u32::try_from(i).ok())
}

impl LocalBackend {
    fn shard_set_by_id(&self, set_id: &str) -> Option<ShardSet> {
        self.shard_sets
            .lock()
            .expect("shard sets lock")
            .iter()
            .find(|s| s.set_id == set_id)
            .cloned()
    }

    fn runs_of_set(&self, set_id: &str) -> Vec<Run> {
        self.runs
            .lock()
            .expect("runs lock")
            .iter()
            .filter(|r| r.child_set_id.as_deref() == Some(set_id))
            .cloned()
            .collect()
    }

    /// Each shard's latest attempt.
    fn latest_shard_runs(&self, set_id: &str) -> Vec<Run> {
        let mut latest: std::collections::BTreeMap<u32, Run> = std::collections::BTreeMap::new();
        for run in self.runs_of_set(set_id) {
            let Some(index) = shard_index(&run) else {
                continue;
            };
            if latest
                .get(&index)
                .is_none_or(|prev| run.attempt > prev.attempt)
            {
                latest.insert(index, run);
            }
        }
        latest.into_values().collect()
    }

    pub(super) fn summary_of(&self, set: ShardSet) -> ShardSetSummary {
        let latest = self.latest_shard_runs(&set.set_id);
        let count = |pred: &dyn Fn(&RunStatus) -> bool| {
            u32::try_from(latest.iter().filter(|r| pred(&r.status)).count()).unwrap_or(u32::MAX)
        };
        let first = set.first.as_i64().unwrap_or(0);
        let last = set.end.as_ref().and_then(Value::as_i64).unwrap_or(first);
        let span = u64::try_from((last - first).abs() + 1).unwrap_or(0);
        let total = u32::try_from(span.div_ceil(u64::from(set.rows_per_shard.max(1)))).ok();
        let furthest_checkpoint = set
            .checkpoints_json
            .as_object()
            .and_then(|m| m.values().filter_map(Value::as_i64).max())
            .map(Value::from);
        ShardSetSummary {
            total,
            done: count(&|s| *s == RunStatus::Success),
            running: count(&|s| matches!(s, RunStatus::Running | RunStatus::Claimed)),
            queued: count(&|s| *s == RunStatus::Queued),
            failed: count(&|s| {
                matches!(
                    s,
                    RunStatus::Failed | RunStatus::Canceled | RunStatus::Timeout
                )
            }),
            furthest_checkpoint,
            set,
        }
    }

    pub(super) fn lab_get_shard_set(&self, run_id: &str) -> Result<Option<ShardSetSummary>> {
        let by_parent = self
            .shard_sets
            .lock()
            .expect("shard sets lock")
            .iter()
            .find(|s| s.parent_run_id == run_id)
            .cloned();
        let set = by_parent.or_else(|| {
            let set_id = self
                .runs
                .lock()
                .expect("runs lock")
                .iter()
                .find(|r| r.run_id == run_id)
                .and_then(|r| r.child_set_id.clone());
            set_id.and_then(|id| self.shard_set_by_id(&id))
        });
        match set {
            Some(set) if set.set_id == BROKEN_SET_ID => Err(broken()),
            Some(set) => Ok(Some(self.summary_of(set))),
            None => Ok(None),
        }
    }

    pub(super) fn lab_list_shard_runs(
        &self,
        set_id: &str,
        after: Option<&RunKey>,
        limit: usize,
    ) -> Result<Vec<Run>> {
        if set_id == BROKEN_SET_ID {
            return Err(broken());
        }
        let mut runs: Vec<Run> = self
            .runs_of_set(set_id)
            .into_iter()
            .filter(|r| {
                after.is_none_or(|k| {
                    (r.scheduled_for, r.run_id.as_str()) < (k.scheduled_for, k.run_id.as_str())
                })
            })
            .collect();
        runs.sort_by(|a, b| {
            b.scheduled_for
                .cmp(&a.scheduled_for)
                .then_with(|| b.run_id.cmp(&a.run_id))
        });
        runs.truncate(limit);
        Ok(runs)
    }

    /// Pause or resume a set. Resuming queues every failed shard again from its checkpoint.
    pub(super) fn lab_set_paused(&self, set_id: &str, paused: bool) -> Result<()> {
        let set = {
            let mut sets = self.shard_sets.lock().expect("shard sets lock");
            let set = sets
                .iter_mut()
                .find(|s| s.set_id == set_id)
                .ok_or_else(|| ChrononError::ParamError(format!("no shard set {set_id}")))?;
            set.paused = paused;
            let set = set.clone();
            drop(sets);
            set
        };
        if paused {
            return Ok(());
        }
        for failed in self
            .latest_shard_runs(set_id)
            .into_iter()
            .filter(|r| r.status == RunStatus::Failed)
        {
            let mut retry = failed.clone();
            retry.run_id = format!("{}-retry{}", failed.run_id, failed.attempt + 1);
            retry.attempt = failed.attempt + 1;
            retry.status = RunStatus::Queued;
            retry.scheduled_for = Utc::now();
            retry.started_at = None;
            retry.finished_at = None;
            retry.duration_ms = None;
            retry.error_json = None;
            retry.stderr_text = None;
            if let (Ok(mut values), Some(index)) = (
                serde_json::from_value::<RunValues>(failed.run_values_json.clone()),
                shard_index(&failed),
            ) {
                if let (Some(shard), Some(checkpoint)) = (
                    values.shard.as_mut(),
                    set.checkpoints_json.get(index.to_string()),
                ) {
                    shard.resume_from = checkpoint.clone();
                }
                values.run.id.clone_from(&retry.run_id);
                values.run.attempt = u32::try_from(retry.attempt).unwrap_or(1);
                retry.run_values_json = serde_json::to_value(values).unwrap_or_default();
            }
            self.store_run(retry);
        }
        Ok(())
    }
}

/// What a seeded sharded run looks like.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SeededShards {
    /// Four shards done and two running.
    InProgress,
    /// Paused after shard 46 failed all four attempts; it had reached `Photo.id` 227,500.
    FailedAndPaused,
    /// Its set can't be read.
    Broken,
}

/// Ids of one seeded sharded run.
#[allow(clippy::struct_field_names)]
pub struct SeededSet {
    pub job_id: String,
    pub run_id: String,
    /// The failed shard's run, for [`SeededShards::FailedAndPaused`].
    pub failed_shard_run_id: String,
}

fn sharding() -> Sharding {
    Sharding {
        cursor: Cursor {
            field: PHOTO_ID.into(),
            order: CursorOrder::Ascending,
        },
        rows_per_shard: ROWS,
        checkpoint_every: 500,
        on_shard_failure: OnShardFailure::PauseAfterRetries,
    }
}

/// A sharded Run now job named `name` with one sharded run started an hour ago.
#[allow(clippy::too_many_lines)]
pub(super) async fn seed_sharded_run(
    local: &LocalBackend,
    valence: &Valence,
    name: &str,
    shape: SeededShards,
) -> anyhow::Result<SeededSet> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    let mut job = Job::new(name, super::E2E_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Manual;
    job.enabled = true;
    job.script_sig_hash = "e2e-sig".into();
    job.concurrency = 4;
    job.on_busy = chronon_core::OnBusy::Queue;
    job.retry_policy_json = json!({
        "max_attempts": 3, "base_delay_ms": 30000_u64,
        "backoff_multiplier": 1.0_f64, "max_delay_ms": 30000_u64
    });
    job.set_sharding(&sharding());
    let job_id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let job = coordinator
        .get_job(&job_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("sharded job {name} missing"))?;

    let started = Utc::now() - Duration::hours(1);
    let mut parent = Run::new(super::E2E_SCRIPT_NAME, started);
    parent.job_id = Some(job_id.clone());
    parent.status = RunStatus::Running;
    parent.started_at = Some(started);
    parent.actor_json = job.actor_json.clone();
    let run_id = parent.run_id.clone();
    local.store_run(parent);

    let mut set = ShardSet::new(&run_id, &job_id, PHOTO_ID, json!(0), ROWS);
    if shape == SeededShards::Broken {
        set.set_id = BROKEN_SET_ID.into();
    }
    set.end = Some(json!(LAST_ID - 1));
    // (zero-based index, latest attempt, status, checkpoint)
    let shards: &[(u32, i32, RunStatus, Option<i64>)] = match shape {
        SeededShards::FailedAndPaused => &[
            (43, 1, RunStatus::Success, Some(219_999)),
            (44, 1, RunStatus::Success, Some(224_999)),
            (45, 4, RunStatus::Failed, Some(227_500)),
        ],
        _ => &[
            (0, 1, RunStatus::Success, Some(4_999)),
            (1, 1, RunStatus::Success, Some(9_999)),
            (2, 2, RunStatus::Success, Some(14_999)),
            (3, 1, RunStatus::Success, Some(19_999)),
            (4, 1, RunStatus::Running, Some(21_000)),
            (5, 1, RunStatus::Running, None),
        ],
    };
    set.paused = shape == SeededShards::FailedAndPaused;
    let mut checkpoints = serde_json::Map::new();
    let mut failed_shard_run_id = String::new();
    for &(index, attempts, status, checkpoint) in shards {
        if let Some(c) = checkpoint {
            checkpoints.insert(index.to_string(), json!(c));
        }
        for attempt in 1..=attempts {
            let last = attempt == attempts;
            let at = started
                + Duration::minutes(i64::from(index))
                + Duration::seconds(i64::from(attempt) * 30);
            let start = i64::from(index) * i64::from(ROWS);
            let mut run = Run::new(super::E2E_SCRIPT_NAME, at);
            run.job_id = Some(job_id.clone());
            run.parent_run_id = Some(run_id.clone());
            run.root_run_id = Some(run_id.clone());
            run.child_set_id = Some(set.set_id.clone());
            run.child_index = i32::try_from(index).ok();
            run.attempt = attempt;
            run.actor_json = job.actor_json.clone();
            run.started_at = Some(at);
            run.status = if last { status } else { RunStatus::Failed };
            if run.status != RunStatus::Running {
                run.finished_at = Some(at + Duration::seconds(20));
                run.duration_ms = Some(20_000);
            }
            if run.status == RunStatus::Failed {
                run.stderr_text = Some(format!(
                    "photo {}: object not found in demo-uploads",
                    start + 2_514
                ));
                run.error_json = Some(json!({
                    "message": format!("backfill_photo_hashes: photo {}: object not found in demo-uploads", start + 2_514)
                }));
            }
            let mut values = RunValues::top_level(&run, &job, RunTrigger::Shard);
            values.shard = Some(ShardValues {
                index,
                number: index + 1,
                count: Some(120),
                cursor_field: PHOTO_ID.into(),
                start: json!(start),
                end: json!(start + i64::from(ROWS)),
                size: ROWS,
                resume_from: if attempt > 1 {
                    checkpoint.map_or_else(|| json!(start), |c| json!(c))
                } else {
                    json!(start)
                },
            });
            run.run_values_json = serde_json::to_value(values)?;
            if last && run.status == RunStatus::Failed {
                failed_shard_run_id.clone_from(&run.run_id);
            }
            local.store_run(run);
        }
    }
    set.checkpoints_json = Value::Object(checkpoints);
    let next = shards.iter().map(|s| s.0).max().unwrap_or(0) + 1;
    set.next_start = json!(i64::from(next) * i64::from(ROWS));
    local.shard_sets.lock().expect("shard sets lock").push(set);
    Ok(SeededSet {
        job_id,
        run_id,
        failed_shard_run_id,
    })
}
