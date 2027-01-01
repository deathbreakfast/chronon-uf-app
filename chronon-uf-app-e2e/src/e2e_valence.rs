//! Process-wide Valence + Higgs + in-memory Chronon for Playwright.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use chrono::Utc;
use chronon_coordinator::{
    snapshot_job_actor_from_valence, validate_external_job_actor_json, ChrononCoordinatorBackend,
    Job, JobRevision, Result as ChrononResult, Run, ScheduleKind, ScriptRegistry,
};
use chronon_core::{ChildPolicy, ChildSet, OnBusy, Result as CoreResult, RunStatus, ScriptContext};
use chronon_executor::ScriptDescriptor;
use gauge::manifest_sync::{
    sync_permission_manifests, PermissionDomainInput, PermissionInput, PermissionManifestInput,
};
use gauge::service;
use gauge::super_user::SUPER_USER_GROUP_NAME;
use higgs::actor_policy::external_actor_json_policy;
use higgs::{HiggsConfig, HiggsValenceFactory};
use valence::{
    register_backend_logical_names, router_key, Actor, DatabaseBackend, DatabaseRouter,
    InMemoryBackend, Model, RegisterBackendLogicalNamesOptions, RouterValenceFactory,
    RouterValenceFactoryConfig, Valence, ValenceFactory, MEM_ENGINE_ID, SQLITE_ENGINE_ID,
};

#[path = "e2e_shards.rs"]
mod e2e_shards;

use e2e_shards::{seed_sharded_run, SeededShards, LAB_CURSORS};

struct E2eState {
    local: Arc<LocalBackend>,
    router: Arc<DatabaseRouter>,
    higgs: Arc<HiggsConfig>,
    chronon_backend: Arc<dyn ChrononCoordinatorBackend>,
    registry: Arc<ScriptRegistry>,
    default_backend_key: String,
    fixtures: Mutex<FixtureIds>,
}

/// Stable fixture ids exposed to seed JSON / Playwright.
#[derive(Clone, Debug, Default)]
pub struct FixtureIds {
    pub script_name: String,
    pub job_id: String,
    pub job_name: String,
    pub run_id: String,
    pub purge_job_id: String,
    pub purge_job_name: String,
    pub purge_run_id: String,
    pub params_job_id: String,
    pub params_job_name: String,
    /// Job only the Chronon admins own; a spec gives the team Can run on it.
    pub access_job_id: String,
    pub access_job_name: String,
    /// Job an outsider asks to view; the owner approves it in Gauge.
    pub request_job_id: String,
    pub request_job_name: String,
    /// Job the team can run from boot; a spec takes Run away between trigger and start.
    pub refused_job_id: String,
    pub refused_job_name: String,
    /// Platform ops' daily purge; Kenji moves it to 04:00.
    pub ops_purge_job_id: String,
    pub ops_purge_job_name: String,
    /// Media's thumbnail job; Ines (Can edit) runs it by hand.
    pub thumbnails_job_id: String,
    pub thumbnails_job_name: String,
    /// Platform ops job whose one run failed; only the rerun story runs it again, so other
    /// specs keep the seeded purge failure.
    pub rerun_job_id: String,
    pub rerun_job_name: String,
    pub rerun_run_id: String,
    /// Runs one at a time, set to skip when busy, with a run going: Run now is refused.
    pub busy_job_id: String,
    pub busy_job_name: String,
    /// Runs one at a time, set to queue, with a run going and one waiting for a slot.
    pub queue_full_job_id: String,
    pub queue_full_job_name: String,
    /// Parent job whose runs spawn `e2e-reindex-part` children.
    pub reindex_job_id: String,
    pub reindex_job_name: String,
    /// Child job: `part` bound to `{child.index}`, five at once.
    pub reindex_part_job_id: String,
    pub reindex_part_job_name: String,
    /// Parent run with 50 children: 23 done, 5 running, 22 waiting for a slot.
    pub reindex_run_id: String,
    /// Parent run whose child 2 of 3 failed after four attempts.
    pub reindex_failed_run_id: String,
    /// Last attempt of that failed child.
    pub reindex_failed_child_run_id: String,
    /// Media's backfill, four shards done and two running.
    pub shard_job_id: String,
    pub shard_run_id: String,
    /// The same shape, for Pause then Resume.
    pub shard_toggle_run_id: String,
    /// Paused after shard 46 failed all its attempts.
    pub shard_failed_run_id: String,
    pub shard_failed_shard_run_id: String,
    /// A sharded run whose shards can't be read.
    pub shard_broken_run_id: String,
}

/// Jobs the resource-access specs change, one per story so lanes never share one.
pub const E2E_ACCESS_JOB_NAME: &str = "e2e-access-rollup";
pub const E2E_REQUEST_JOB_NAME: &str = "e2e-access-request";
pub const E2E_REFUSED_JOB_NAME: &str = "e2e-access-refused";

async fn seed_manual_job(
    coordinator: &dyn ChrononCoordinatorBackend,
    valence: &Valence,
    name: &str,
) -> anyhow::Result<String> {
    let mut job = Job::new(name, E2E_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Manual;
    job.enabled = true;
    job.script_sig_hash = "e2e-sig".into();
    let id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(id)
}

static E2E_STATE: OnceLock<Arc<E2eState>> = OnceLock::new();

/// Lab script name registered into the in-process registry.
pub const E2E_SCRIPT_NAME: &str = "e2e_echo";
pub const E2E_JOB_NAME: &str = "e2e-nightly";
/// Lab script with one integer parameter, for typed Run now fields.
pub const E2E_PURGE_SCRIPT_NAME: &str = "e2e_purge";
/// Job whose newest run failed on all four attempts.
pub const E2E_PURGE_JOB_NAME: &str = "e2e-session-purge";
/// Job with a stored `older_than_days: 30` that Run now specs run by hand.
pub const E2E_PARAMS_JOB_NAME: &str = "e2e-weekly-export";
/// Group that holds `ChrononAdmin`; default owner of every job bundle made at boot.
pub const CHRONON_ADMINS_GROUP_ID: &str = "chronon.admins";
/// Display name of [`CHRONON_ADMINS_GROUP_ID`].
pub const CHRONON_ADMINS_LABEL: &str = "Chronon admins";
/// A team mirrored into Gauge the way Polaron does it: a managed group with `member` on it.
pub const E2E_TEAM_GROUP_ID: &str = "polaron_team_ops";
/// Display name of [`E2E_TEAM_GROUP_ID`].
pub const E2E_TEAM_NAME: &str = "Platform ops";
/// Ada's team, which owns the thumbnail job.
pub const E2E_MEDIA_GROUP_ID: &str = "polaron_team_media";
/// Display name of [`E2E_MEDIA_GROUP_ID`].
pub const E2E_MEDIA_NAME: &str = "Media";
/// Platform ops' purge job (Kenji's team owns it).
pub const E2E_OPS_PURGE_JOB_NAME: &str = "purge-expired-sessions";
/// Media's thumbnail job (Ada's team owns it; Ines can edit it).
pub const E2E_THUMBNAILS_JOB_NAME: &str = "nightly-thumbnails";
/// Platform ops job the rerun story runs again.
pub const E2E_RERUN_JOB_NAME: &str = "e2e-cache-purge";
/// Full job set to skip when busy; Run now on it is refused.
pub const E2E_BUSY_JOB_NAME: &str = "e2e-full-export";
/// Full job set to queue; its queued run waits for a slot.
pub const E2E_QUEUE_FULL_JOB_NAME: &str = "e2e-full-reindex";
/// Media's photo backfill, walking `Photo.id` in shards.
pub const E2E_SHARD_JOB_NAME: &str = "backfill-photo-hashes";
/// A second backfill the Pause and Resume spec flips.
pub const E2E_SHARD_TOGGLE_JOB_NAME: &str = "backfill-photo-sizes";
/// A backfill that paused after a shard failed.
pub const E2E_SHARD_FAILED_JOB_NAME: &str = "backfill-photo-exif";
/// A backfill whose shards can't be read.
pub const E2E_SHARD_BROKEN_JOB_NAME: &str = "backfill-photo-tags";

/// While set, the lab coordinator fails every run read, as a coordinator that stopped
/// answering would; list pages show their load error with Try again.
static FAIL_COORDINATOR: AtomicBool = AtomicBool::new(false);

/// Make run reads fail (`true`) or work again (`false`).
pub fn set_fail_coordinator(fail: bool) {
    FAIL_COORDINATOR.store(fail, Ordering::SeqCst);
}

fn coordinator_down() -> ChrononResult<()> {
    if FAIL_COORDINATOR.load(Ordering::SeqCst) {
        Err(chronon_core::ChrononError::Internal(
            "coordinator unavailable (lab)".into(),
        ))
    } else {
        Ok(())
    }
}

/// While set, Run now leaves new runs queued until [`release_held_runs`] starts them, so a
/// spec can change someone's access between the trigger and the start.
static HOLD_RUNS: AtomicBool = AtomicBool::new(false);

/// Hold (or stop holding) new runs in the queue.
pub fn set_hold_runs(hold: bool) {
    HOLD_RUNS.store(hold, Ordering::SeqCst);
}

fn e2e_echo_invoke(
    _ctx: Box<dyn ScriptContext>,
    _params: serde_json::Value,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = CoreResult<()>> + Send + 'static>> {
    Box::pin(async { Ok(()) })
}

/// Lab script with typed parameters, for the create form's per-field checks.
pub const E2E_THUMBNAILS_SCRIPT_NAME: &str = "e2e_thumbnails";

fn e2e_script_registry() -> ScriptRegistry {
    let mut registry = ScriptRegistry::new();
    let desc: &'static ScriptDescriptor = Box::leak(Box::new(ScriptDescriptor::new(
        E2E_SCRIPT_NAME,
        e2e_echo_invoke,
    )));
    registry.register(desc);
    let purge: &'static ScriptDescriptor = Box::leak(Box::new(
        ScriptDescriptor::with_signature(
            E2E_PURGE_SCRIPT_NAME,
            e2e_echo_invoke,
            r#"{"older_than_days":"i64"}"#,
            0xe2e0_9a12,
        )
        .with_description("Deletes sessions nobody has used for a while."),
    ));
    registry.register(purge);
    let thumbnails: &'static ScriptDescriptor = Box::leak(Box::new(
        ScriptDescriptor::with_signature(
            E2E_THUMBNAILS_SCRIPT_NAME,
            e2e_echo_invoke,
            r#"{"bucket":"String","max_width":"i64"}"#,
            0x7468_756d_6273,
        )
        .with_description("Makes thumbnails for new uploads."),
    ));
    registry.register(thumbnails);
    let reindex_part: &'static ScriptDescriptor = Box::leak(Box::new(
        ScriptDescriptor::with_signature(
            E2E_REINDEX_PART_SCRIPT_NAME,
            e2e_echo_invoke,
            r#"{"part":{"type":"u32","bind":"child.index"},"parts":"u32","batch_size":"u32"}"#,
            0x7265_696e_6478,
        )
        .with_description("Reindexes one part of the search index."),
    ));
    registry.register(reindex_part);
    registry
}

/// Lab script a child job runs; `part` is bound to `child.index`.
pub const E2E_REINDEX_PART_SCRIPT_NAME: &str = "e2e_reindex_part";
pub const E2E_REINDEX_JOB_NAME: &str = "e2e-reindex-search";
pub const E2E_REINDEX_PART_JOB_NAME: &str = "e2e-reindex-part";

#[derive(Default)]
struct LocalBackend {
    jobs: Mutex<Vec<Job>>,
    runs: Mutex<Vec<Run>>,
    child_sets: Mutex<Vec<ChildSet>>,
    revisions: Mutex<Vec<(String, JobRevision)>>,
    /// Shard sets of sharded runs, beside the runs that point at them.
    shard_sets: Mutex<Vec<chronon_core::ShardSet>>,
    /// Rebuilds a run's stored actor into its own Valence when the run starts, as the host's
    /// Chronon context factory does.
    actor_factory: OnceLock<RouterValenceFactory>,
}

impl LocalBackend {
    /// Records a revision the way the Chronon store does on every saved change.
    fn append_revision(&self, job: &Job, changed_by: serde_json::Value) {
        let snapshot = serde_json::to_value(job).unwrap_or_default();
        let revision = JobRevision::new(&job.job_id, job.current_revision, changed_by, snapshot);
        self.revisions
            .lock()
            .expect("revisions lock")
            .push((job.job_id.clone(), revision));
    }

    /// The owner a saved job keeps, by production's rule (`chronon-uf-embedded`): a
    /// platform or System job keeps its actor, so an admin's edit doesn't rebind it to
    /// them; any other job (and a new one) takes the saver's actor.
    fn actor_on_save(
        existing: Option<&Job>,
        valence: &Valence,
    ) -> ChrononResult<serde_json::Value> {
        match existing {
            Some(e) if validate_external_job_actor_json(&e.actor_json).is_err() => {
                Ok(e.actor_json.clone())
            }
            _ => chronon_coordinator::snapshot_actor_json(valence),
        }
    }

    fn store_job(&self, job: Job) {
        let mut jobs = self.jobs.lock().expect("local backend lock");
        if let Some(existing) = jobs
            .iter_mut()
            .find(|existing| existing.job_id == job.job_id)
        {
            *existing = job;
        } else {
            jobs.push(job);
        }
    }

    /// Start a queued run the way Chronon's executor does: rebuild the actor that triggered
    /// it, and check again, as that actor, that it still holds Run on the job. A refused run
    /// ends Failed with the refusal text and is not retried; System runs start unchecked.
    async fn start_run(&self, run_id: &str) {
        let Some(mut run) = self.get_run(run_id).await.ok().flatten() else {
            return;
        };
        if run.status != RunStatus::Queued {
            return;
        }
        let job = match run.job_id.as_deref() {
            Some(id) => self.get_job(id).await,
            None => None,
        };
        let refused = match (
            job.as_ref(),
            chronon_backend::is_system_actor(&run.actor_json),
        ) {
            (Some(job), false) => {
                let resource = chronon_backend::core_job_resource_id(job);
                (!self.actor_can_run(&run.actor_json, &resource).await)
                    .then(|| chronon_backend::refused_text("Run", &resource))
            }
            _ => None,
        };
        let now = Utc::now();
        run.started_at = Some(now);
        run.finished_at = Some(now);
        if let Some(text) = refused {
            run.status = RunStatus::Failed;
            run.duration_ms = Some(0);
            run.error_json = Some(serde_json::json!({ "message": text }));
        } else {
            run.status = RunStatus::Success;
            run.duration_ms = Some(15);
        }
        self.store_run(run);
    }

    /// Whether `actor_json` holds Run on job `resource`, checked as that actor.
    async fn actor_can_run(&self, actor_json: &serde_json::Value, resource: &str) -> bool {
        use gauge::resource_permissions::{permission_name, ResourceAction};
        let Some(factory) = self.actor_factory.get() else {
            return false;
        };
        let Ok(actor) = factory.build(actor_json) else {
            return false;
        };
        let name = permission_name(
            chronon_app::permissions::CHRONON_JOB,
            resource,
            ResourceAction::Run,
        );
        let _caller = gauge::instrumentation::PermissionCheckCallerGuard::new("run_start");
        service::actor_can(&actor, &name).await.unwrap_or(false)
    }

    /// Start every run [`set_hold_runs`] kept queued.
    async fn release_held_runs(&self) -> usize {
        let queued: Vec<String> = self
            .runs
            .lock()
            .expect("runs lock")
            .iter()
            .filter(|r| r.status == RunStatus::Queued)
            .map(|r| r.run_id.clone())
            .collect();
        for id in &queued {
            self.start_run(id).await;
        }
        queued.len()
    }

    fn store_run(&self, run: Run) {
        let mut runs = self.runs.lock().expect("runs lock");
        if let Some(existing) = runs.iter_mut().find(|r| r.run_id == run.run_id) {
            *existing = run;
        } else {
            runs.push(run);
        }
    }
}

#[async_trait]
impl ChrononCoordinatorBackend for LocalBackend {
    async fn load_jobs_from_db(&self) -> ChrononResult<()> {
        Ok(())
    }

    async fn list_child_sets(&self, run_id: &str) -> ChrononResult<Vec<ChildSet>> {
        Ok(self
            .child_sets
            .lock()
            .expect("child sets lock")
            .iter()
            .filter(|set| set.parent_run_id == run_id)
            .cloned()
            .collect())
    }

    async fn list_set_runs(
        &self,
        set_id: &str,
        offset: usize,
        limit: usize,
    ) -> ChrononResult<Vec<Run>> {
        let mut runs: Vec<Run> = self
            .runs
            .lock()
            .expect("runs lock")
            .iter()
            .filter(|r| r.child_set_id.as_deref() == Some(set_id))
            .cloned()
            .collect();
        runs.sort_by_key(|r| (r.child_index, r.attempt));
        Ok(runs.into_iter().skip(offset).take(limit).collect())
    }

    async fn upsert_job(&self, job: Job) -> ChrononResult<()> {
        validate_external_job_actor_json(&job.actor_json)?;
        LAB_CURSORS.validate(&job)?;
        self.store_job(job);
        Ok(())
    }

    async fn upsert_job_with_valence(&self, valence: &Valence, mut job: Job) -> ChrononResult<()> {
        LAB_CURSORS.validate(&job)?;
        let existing = self.get_job(&job.job_id).await;
        if existing.is_some() {
            job.actor_json = Self::actor_on_save(existing.as_ref(), valence)?;
        } else {
            snapshot_job_actor_from_valence(&mut job, valence)?;
            job.current_revision = job.current_revision.max(1);
            self.append_revision(&job, job.actor_json.clone());
        }
        self.store_job(job);
        Ok(())
    }

    async fn get_job(&self, job_id: &str) -> Option<Job> {
        self.jobs
            .lock()
            .expect("local backend lock")
            .iter()
            .find(|job| job.job_id == job_id)
            .cloned()
    }

    async fn get_job_by_name(&self, job_name: &str) -> Option<Job> {
        self.jobs
            .lock()
            .expect("local backend lock")
            .iter()
            .find(|job| job.job_name == job_name)
            .cloned()
    }

    async fn list_jobs(&self) -> Vec<Job> {
        self.jobs.lock().expect("local backend lock").clone()
    }

    async fn list_runs(
        &self,
        job_id: Option<&str>,
        status: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> ChrononResult<Vec<Run>> {
        coordinator_down()?;
        let mut runs = self.runs.lock().expect("runs lock").clone();
        if let Some(jid) = job_id {
            runs.retain(|r| r.job_id.as_deref() == Some(jid));
        }
        if let Some(st) = status {
            runs.retain(|r| r.status.to_string() == st);
        }
        Ok(runs.into_iter().skip(offset).take(limit).collect())
    }

    async fn get_run(&self, run_id: &str) -> ChrononResult<Option<Run>> {
        coordinator_down()?;
        Ok(self
            .runs
            .lock()
            .expect("runs lock")
            .iter()
            .find(|r| r.run_id == run_id)
            .cloned())
    }

    async fn pause_job(&self, job_id: &str) -> ChrononResult<()> {
        let mut jobs = self.jobs.lock().expect("local backend lock");
        if let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) {
            job.enabled = false;
        }
        Ok(())
    }

    async fn resume_job(&self, job_id: &str) -> ChrononResult<()> {
        let mut jobs = self.jobs.lock().expect("local backend lock");
        if let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) {
            job.enabled = true;
        }
        Ok(())
    }

    async fn list_revisions(&self, job_id_or_name: &str) -> ChrononResult<Vec<JobRevision>> {
        let job_id = self
            .get_job(job_id_or_name)
            .await
            .or(self.get_job_by_name(job_id_or_name).await)
            .map(|j| j.job_id);
        let Some(job_id) = job_id else {
            return Ok(Vec::new());
        };
        Ok(self
            .revisions
            .lock()
            .expect("revisions lock")
            .iter()
            .filter(|(id, _)| id == &job_id)
            .map(|(_, rev)| rev.clone())
            .collect())
    }

    async fn update_job_config(&self, _job_id: &str, updated: Job) -> ChrononResult<()> {
        self.upsert_job(updated).await
    }

    async fn update_job_config_with_valence(
        &self,
        valence: &Valence,
        job_id: &str,
        updated: Job,
    ) -> ChrononResult<()> {
        // Like production: a platform job keeps its owner and a user job takes the
        // saver's actor (`actor_on_save`). The revision is the one the caller counted up
        // (`apply_update_payload_to_job`), and history records a revision, with who saved
        // it, only when that number changed.
        LAB_CURSORS.validate(&updated)?;
        let mut updated = updated;
        let existing = self.get_job(job_id).await;
        updated.actor_json = Self::actor_on_save(existing.as_ref(), valence)?;
        if existing.is_none_or(|e| e.current_revision != updated.current_revision) {
            let changed_by = chronon_coordinator::snapshot_actor_json(valence)?;
            self.append_revision(&updated, changed_by);
        }
        self.store_job(updated);
        Ok(())
    }

    async fn run_now(&self, job_id: &str) -> ChrononResult<String> {
        self.run_now_with_params(job_id, None).await
    }

    async fn run_now_with_params(
        &self,
        job_id: &str,
        params_override: Option<serde_json::Value>,
    ) -> ChrononResult<String> {
        self.run_now_with_params_and_actor(job_id, params_override, None)
            .await
    }

    async fn run_now_with_params_and_actor(
        &self,
        job_id: &str,
        params_override: Option<serde_json::Value>,
        actor_override: Option<serde_json::Value>,
    ) -> ChrononResult<String> {
        let job = self
            .get_job(job_id)
            .await
            .ok_or_else(|| chronon_core::ChrononError::JobNotFound(job_id.into()))?;
        // The claim check Chronon runs: a full job set to skip when busy refuses Run now.
        let active = self
            .runs
            .lock()
            .expect("runs lock")
            .iter()
            .filter(|r| {
                r.job_id.as_deref() == Some(job.job_id.as_str())
                    && matches!(r.status, RunStatus::Claimed | RunStatus::Running)
            })
            .count();
        if job.on_busy == OnBusy::Skip
            && active >= usize::try_from(job.concurrency.max(1)).unwrap_or(1)
        {
            return Err(chronon_core::ChrononError::Busy {
                job_id: job.job_id.clone(),
                active: i64::try_from(active).unwrap_or(i64::MAX),
                limit: job.concurrency,
            });
        }
        let now = Utc::now();
        let mut run = Run::new(job.script_name.clone(), now);
        run.job_id = Some(job.job_id.clone());
        run.status = RunStatus::Queued;
        run.actor_json = actor_override.unwrap_or_else(|| job.actor_json.clone());
        run.params_json = params_override.unwrap_or(job.params_json);
        let run_id = run.run_id.clone();
        self.store_run(run);
        if !HOLD_RUNS.load(Ordering::SeqCst) {
            self.start_run(&run_id).await;
        }
        Ok(run_id)
    }

    async fn get_shard_set(
        &self,
        run_id: &str,
    ) -> ChrononResult<Option<chronon_core::ShardSetSummary>> {
        coordinator_down()?;
        self.lab_get_shard_set(run_id)
    }

    async fn list_shard_runs(
        &self,
        set_id: &str,
        after: Option<&chronon_core::RunKey>,
        limit: usize,
    ) -> ChrononResult<Vec<Run>> {
        coordinator_down()?;
        self.lab_list_shard_runs(set_id, after, limit)
    }

    async fn pause_set(&self, set_id: &str) -> ChrononResult<()> {
        self.lab_set_paused(set_id, true)
    }

    async fn resume_set(&self, set_id: &str) -> ChrononResult<()> {
        self.lab_set_paused(set_id, false)
    }

    async fn list_cursor_fields(&self) -> ChrononResult<Vec<chronon_core::CursorFieldInfo>> {
        LAB_CURSORS.describe().await
    }
}

struct HiggsFactory(RouterValenceFactory);

impl HiggsValenceFactory for HiggsFactory {
    fn build(&self, actor_json: &serde_json::Value) -> anyhow::Result<Valence> {
        self.0.build(actor_json).map_err(|e| anyhow::anyhow!("{e}"))
    }
}

fn prepare_env() {
    valence::deletion::register_noop_deletion_dispatcher_for_tests();
    valence::clear_for_test();
    // SAFETY: host boot only.
    unsafe {
        if std::env::var_os("VALENCE_OWNERSHIP_UNIFIED_FETCH").is_none() {
            std::env::set_var("VALENCE_OWNERSHIP_UNIFIED_FETCH", "0");
        }
    }
}

async fn seed_user(id: &str, email_verified: bool, valence: &Valence) {
    let now = Utc::now();
    let confirmed_at = email_verified.then_some(now);
    let user = lepton::generated::User::new(
        Some(lepton::generated::UserUserType::Person),
        Some("e2e-password-hash".to_string()),
        Some(lepton::generated::UserStatus::Active),
        None,
        None,
        confirmed_at,
        None,
        None,
        now,
        now,
    )
    .expect("build user");
    lepton::generated::User::upsert(id, user, valence, valence::use_!(r#"**Test:** Fixture **User** save for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#))
        .await
        .expect("upsert user");
}

/// Gives `id` a Lepton profile so the job pages can show `display_name` instead of the id.
async fn seed_profile(id: &str, display_name: &str, valence: &Valence) {
    let now = Utc::now();
    let profile = lepton::generated::UserProfile::new(
        valence::RecordId::new("user", id),
        display_name.to_string(),
        display_name.to_string(),
        now,
        now,
        None,
    )
    .expect("build profile");
    lepton::generated::UserProfile::create(profile, valence, valence::use_!(r#"**Test:** Fixture **User Profile** save for `e2e_valence` so the suite can assert a person shows by display name. CI and developers running the suite only."#))
        .await
        .expect("create profile");
}

async fn seed_super_user_with_member(system: &Valence, member_user_id: &str) {
    let super_group = gauge::generated::PermissionGroup::new(
        None,
        None,
        None,
        SUPER_USER_GROUP_NAME.to_string(),
        Some("super users".to_string()),
        Utc::now(),
        Utc::now(),
    )
    .expect("build super user group");
    let created =
        gauge::generated::PermissionGroup::upsert("super_user_group", super_group, system, valence::use_!(r#"**Test:** Fixture **Permission Group** save for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#))
            .await
            .expect("upsert super user group");

    let member = lepton::generated::User::get(member_user_id, system, valence::use_!(r#"**Test:** Fixture **User** load for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#))
        .await
        .expect("query member")
        .expect("member exists");
    let principal = gauge::generated::PermissionUserPrincipal::upsert(
        &format!("user:{member_user_id}"),
        gauge::generated::PermissionUserPrincipal::new(
            member.id().expect("member id").clone(),
            member_user_id.to_string(),
        )
        .expect("new principal"),
        system,
        valence::use_!(r#"**Test:** Fixture **Permission User Principal** save for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#),
    )
    .await
    .expect("upsert principal");
    created
        .relate_to_owner_record(
            principal.id().expect("principal id"),
            system,
            valence::use_!(r#"**Test:** Fixture **owner edge** write in `e2e_valence` so the suite can arrange Gauge super-user membership. CI and developers running the suite only."#),
        )
        .await
        .expect("relate super owner");
    created
        .relate_to_member_record(
            principal.id().expect("principal id"),
            system,
            valence::use_!(r#"**Test:** Fixture **member edge** write in `e2e_valence` so the suite can arrange Gauge super-user membership. CI and developers running the suite only."#),
        )
        .await
        .expect("relate super member");
}

async fn demote_admin_from_super_user(system: &Valence) {
    let Some(super_group) = gauge::generated::PermissionGroup::get("super_user_group", system, valence::use_!(r#"**Test:** Fixture **Permission Group** load for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#))
        .await
        .expect("get super user group")
    else {
        return;
    };
    let Some(principal) = gauge::generated::PermissionUserPrincipal::get("user:admin", system, valence::use_!(r#"**Test:** Fixture **Permission User Principal** load for `e2e_valence` so the suite can arrange and assert persistence behavior. CI and developers running the suite only."#))
        .await
        .expect("get admin principal")
    else {
        return;
    };
    let pid = principal.id().expect("principal id").clone();
    let _ = super_group
        .unrelate_from_member_record(
            &pid,
            system,
            valence::use_!(r#"**Test:** Fixture **member edge** remove in `e2e_valence` so the suite can demote a user from super-user after grants. CI and developers running the suite only."#),
        )
        .await;
    let _ = super_group
        .unrelate_from_owner_record(
            &pid,
            system,
            valence::use_!(r#"**Test:** Fixture **owner edge** remove in `e2e_valence` so the suite can demote a user from super-user after grants. CI and developers running the suite only."#),
        )
        .await;
}

fn chronon_admin_manifest() -> PermissionManifestInput {
    PermissionManifestInput {
        app_id: "chronon".into(),
        domains: vec![PermissionDomainInput {
            key: "chronon".into(),
            name: "Chronon".into(),
            description: "Chronon job scheduling administration".into(),
            permissions: vec![PermissionInput {
                name: "ChrononAdmin".into(),
                description: "Administer Chronon jobs, run-now, and schedule edits".into(),
            }],
        }],
    }
}

async fn grant_chronon_admin(admin_ctx: &Valence, user_id: &str) {
    let perms = service::list_permissions(admin_ctx, None)
        .await
        .expect("list permissions");
    let chronon_admin = perms
        .into_iter()
        .find(|p| p.name == "ChrononAdmin")
        .expect("ChrononAdmin after sync");
    service::grant_permission_to_user(&chronon_admin.id, user_id, admin_ctx)
        .await
        .expect("grant ChrononAdmin");
}

/// The host's admin group: holds `ChrononAdmin`, with `admin` as its member and owner.
async fn seed_chronon_admins_group(system: &Valence) {
    gauge::resource_permissions::ensure_group_granted_permission(
        system,
        CHRONON_ADMINS_GROUP_ID,
        CHRONON_ADMINS_LABEL,
        "People who administer Chronon",
        "ChrononAdmin",
        &[],
    )
    .await
    .expect("seed Chronon admins group");
    service::add_group_member_user(CHRONON_ADMINS_GROUP_ID, "admin", system)
        .await
        .expect("add admin to Chronon admins");
    // Members of the default owner group hold every action on a job; changing who has
    // access takes an owner of that group, as in Gauge's own group pages.
    service::add_group_owner_user(CHRONON_ADMINS_GROUP_ID, "admin", system)
        .await
        .expect("make admin an owner of Chronon admins");
}

/// A team group as Polaron's mirror makes it: managed, owned by `admin`, with `member`.
async fn seed_team(system: &Valence) {
    service::create_managed_group(
        E2E_TEAM_GROUP_ID,
        E2E_TEAM_NAME,
        "Mirrored from the Platform ops team",
        Some("admin"),
        Some("polaron"),
        Some("ops"),
        system,
    )
    .await
    .expect("create team group");
    service::add_group_member_user(E2E_TEAM_GROUP_ID, "member", system)
        .await
        .expect("add member to the team");
    service::add_group_member_user(E2E_TEAM_GROUP_ID, "kenji", system)
        .await
        .expect("add Kenji to the team");
    service::create_managed_group(
        E2E_MEDIA_GROUP_ID,
        E2E_MEDIA_NAME,
        "Mirrored from the Media team",
        Some("admin"),
        Some("polaron"),
        Some("media"),
        system,
    )
    .await
    .expect("create Media team group");
    service::add_group_member_user(E2E_MEDIA_GROUP_ID, "ada", system)
        .await
        .expect("add Ada to Media");
}

async fn bootstrap_chronon_fixtures(
    local: &LocalBackend,
    valence: &Valence,
) -> anyhow::Result<FixtureIds> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    let mut job = Job::new(E2E_JOB_NAME, E2E_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Cron;
    job.cron_expr = Some("0 * * * *".into());
    job.enabled = true;
    job.script_sig_hash = "e2e-sig".into();
    let job_id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // A finished run from before per-job access, recorded directly.
    let now = Utc::now();
    let mut run = Run::new(E2E_SCRIPT_NAME.to_string(), now);
    run.job_id = Some(job_id.clone());
    run.status = RunStatus::Success;
    run.started_at = Some(now);
    run.finished_at = Some(now);
    run.duration_ms = Some(15);
    run.actor_json = coordinator
        .get_job(&job_id)
        .await
        .map(|j| j.actor_json)
        .unwrap_or_default();
    let run_id = run.run_id.clone();
    local.store_run(run);

    let (purge_job_id, purge_run_id) = seed_failed_purge(local, valence).await?;
    let (rerun_job_id, rerun_run_id) = seed_failed_once(local, valence).await?;

    let mut params_job = Job::new(E2E_PARAMS_JOB_NAME, E2E_PURGE_SCRIPT_NAME);
    params_job.schedule_kind = ScheduleKind::Cron;
    params_job.cron_expr = Some("0 4 * * 1".into());
    params_job.enabled = true;
    params_job.script_sig_hash = "e2e-sig".into();
    params_job.params_json = serde_json::json!({"older_than_days": 30});
    let params_job_id = params_job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, params_job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let busy_job_id = seed_full_job(local, valence, E2E_BUSY_JOB_NAME, OnBusy::Skip).await?;
    let queue_full_job_id =
        seed_full_job(local, valence, E2E_QUEUE_FULL_JOB_NAME, OnBusy::Queue).await?;

    let access_job_id = seed_manual_job(coordinator, valence, E2E_ACCESS_JOB_NAME).await?;
    let request_job_id = seed_manual_job(coordinator, valence, E2E_REQUEST_JOB_NAME).await?;
    let refused_job_id = seed_manual_job(coordinator, valence, E2E_REFUSED_JOB_NAME).await?;

    let reindex = seed_child_sets(local, valence).await?;

    let mut ops_purge = Job::new(E2E_OPS_PURGE_JOB_NAME, E2E_PURGE_SCRIPT_NAME);
    ops_purge.schedule_kind = ScheduleKind::Cron;
    ops_purge.cron_expr = Some("0 3 * * *".into());
    ops_purge.enabled = true;
    ops_purge.script_sig_hash = "e2e-sig".into();
    ops_purge.params_json = serde_json::json!({"older_than_days": 30});
    let ops_purge_job_id = ops_purge.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, ops_purge)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let shards =
        seed_sharded_run(local, valence, E2E_SHARD_JOB_NAME, SeededShards::InProgress).await?;
    let toggle = seed_sharded_run(
        local,
        valence,
        E2E_SHARD_TOGGLE_JOB_NAME,
        SeededShards::InProgress,
    )
    .await?;
    let failed = seed_sharded_run(
        local,
        valence,
        E2E_SHARD_FAILED_JOB_NAME,
        SeededShards::FailedAndPaused,
    )
    .await?;
    let broken = seed_sharded_run(
        local,
        valence,
        E2E_SHARD_BROKEN_JOB_NAME,
        SeededShards::Broken,
    )
    .await?;

    let mut thumbnails = Job::new(E2E_THUMBNAILS_JOB_NAME, E2E_THUMBNAILS_SCRIPT_NAME);
    thumbnails.schedule_kind = ScheduleKind::Cron;
    thumbnails.cron_expr = Some("0 2 * * *".into());
    thumbnails.enabled = true;
    thumbnails.script_sig_hash = "e2e-sig".into();
    thumbnails.params_json = serde_json::json!({"bucket": "uploads", "max_width": 800});
    let thumbnails_job_id = thumbnails.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, thumbnails)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(FixtureIds {
        access_job_id,
        access_job_name: E2E_ACCESS_JOB_NAME.into(),
        request_job_id,
        request_job_name: E2E_REQUEST_JOB_NAME.into(),
        refused_job_id,
        refused_job_name: E2E_REFUSED_JOB_NAME.into(),
        script_name: E2E_SCRIPT_NAME.into(),
        job_id,
        job_name: E2E_JOB_NAME.into(),
        run_id,
        purge_job_id,
        purge_job_name: E2E_PURGE_JOB_NAME.into(),
        purge_run_id,
        params_job_id,
        params_job_name: E2E_PARAMS_JOB_NAME.into(),
        ops_purge_job_id,
        ops_purge_job_name: E2E_OPS_PURGE_JOB_NAME.into(),
        thumbnails_job_id,
        thumbnails_job_name: E2E_THUMBNAILS_JOB_NAME.into(),
        rerun_job_id,
        rerun_job_name: E2E_RERUN_JOB_NAME.into(),
        rerun_run_id,
        busy_job_id,
        busy_job_name: E2E_BUSY_JOB_NAME.into(),
        queue_full_job_id,
        queue_full_job_name: E2E_QUEUE_FULL_JOB_NAME.into(),
        shard_job_id: shards.job_id,
        shard_run_id: shards.run_id,
        shard_toggle_run_id: toggle.run_id,
        shard_failed_run_id: failed.run_id,
        shard_failed_shard_run_id: failed.failed_shard_run_id,
        shard_broken_run_id: broken.run_id,
        reindex_job_name: E2E_REINDEX_JOB_NAME.into(),
        reindex_part_job_name: E2E_REINDEX_PART_JOB_NAME.into(),
        ..reindex
    })
}

/// One child run of `set`, attempt `attempt`, in `status`.
fn child_run(
    parent: &Run,
    set: &ChildSet,
    child_job: &Job,
    index: u32,
    attempt: i32,
    status: RunStatus,
) -> Run {
    let now = Utc::now();
    let created = parent.scheduled_for + chrono::Duration::seconds(i64::from(index));
    let mut run = Run::new(E2E_REINDEX_PART_SCRIPT_NAME, created);
    run.job_id = Some(child_job.job_id.clone());
    run.status = status;
    run.attempt = attempt;
    run.parent_run_id = Some(parent.run_id.clone());
    run.root_run_id = Some(parent.run_id.clone());
    run.child_set_id = Some(set.set_id.clone());
    run.child_index = i32::try_from(index).ok();
    run.actor_json = parent.actor_json.clone();
    run.params_json = serde_json::json!({"part": index, "parts": set.count, "batch_size": 500});
    run.run_values_json = serde_json::json!({
        "run": {"id": run.run_id, "attempt": attempt},
        "job": {"id": child_job.job_id, "name": child_job.job_name},
        "script": {"name": E2E_REINDEX_PART_SCRIPT_NAME},
        "root": {"run_id": parent.run_id},
        "depth": 1,
        "parent": {"run_id": parent.run_id, "params": {}, "output": {}},
        "child": {
            "index": index,
            "number": index + 1,
            "count": set.count,
            "key": null,
            "item": null,
            "set_id": set.set_id,
        },
    });
    match status {
        RunStatus::Success | RunStatus::Failed => {
            run.started_at = Some(created);
            run.finished_at = Some(created + chrono::Duration::seconds(40));
            run.duration_ms = Some(40_000);
        }
        RunStatus::Running => run.started_at = Some(now - chrono::Duration::seconds(20)),
        _ => {}
    }
    if status == RunStatus::Success {
        run.outputs_json = serde_json::json!({"indexed": 500});
    }
    if status == RunStatus::Failed {
        run.error_json = Some(serde_json::json!({ "message": "search node timed out" }));
    }
    run
}

/// A parent job, its child job, a parent run whose 50 children are partway through, and a
/// finished parent run, two days ago, whose child 2 of 3 failed after four attempts.
async fn seed_child_sets(local: &LocalBackend, valence: &Valence) -> anyhow::Result<FixtureIds> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    let mut parent = Job::new(E2E_REINDEX_JOB_NAME, E2E_SCRIPT_NAME);
    parent.schedule_kind = ScheduleKind::Manual;
    parent.enabled = true;
    parent.script_sig_hash = "e2e-sig".into();
    let parent_id = parent.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, parent)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let mut child = Job::new(E2E_REINDEX_PART_JOB_NAME, E2E_REINDEX_PART_SCRIPT_NAME);
    child.schedule_kind = ScheduleKind::Child {
        parent_job_id: parent_id.clone(),
    };
    child.enabled = true;
    child.script_sig_hash = "e2e-sig".into();
    child.concurrency = 5;
    // Children past the five slots wait for one, so the job queues when busy.
    child.on_busy = OnBusy::Queue;
    child.params_json =
        serde_json::json!({"part": "{child.index}", "parts": "{child.count}", "batch_size": 500});
    child.set_child_policy(&ChildPolicy::default());
    let child_id = child.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, child)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let child = coordinator
        .get_job(&child_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("child job missing"))?;
    let actor = coordinator
        .get_job(&parent_id)
        .await
        .map(|j| j.actor_json)
        .unwrap_or_default();

    // Running parent: 23 done, 5 running, 22 waiting.
    let at = Utc::now() - chrono::Duration::minutes(5);
    let mut running = Run::new(E2E_SCRIPT_NAME, at);
    running.job_id = Some(parent_id.clone());
    running.status = RunStatus::Running;
    running.started_at = Some(at);
    running.actor_json = actor.clone();
    running.run_values_json = serde_json::json!({"run": {"id": running.run_id}});
    let mut set = ChildSet::new(running.run_id.clone(), child_id.clone(), 50);
    set.succeeded = 23;
    set.created_at = at;
    for index in 0..50 {
        let status = match index {
            0..23 => RunStatus::Success,
            23..28 => RunStatus::Running,
            _ => RunStatus::Queued,
        };
        local.store_run(child_run(&running, &set, &child, index, 1, status));
    }
    let reindex_run_id = running.run_id.clone();
    local.store_run(running);
    local.child_sets.lock().expect("child sets lock").push(set);

    // Finished parent: child 2 of 3 failed on all four attempts. Two days back, so the Runs
    // list's last 24 hours keep the purge job's run as the only retried one.
    let at = Utc::now() - chrono::Duration::days(2);
    let mut failed = Run::new(E2E_SCRIPT_NAME, at);
    failed.job_id = Some(parent_id.clone());
    failed.status = RunStatus::Failed;
    failed.started_at = Some(at);
    failed.finished_at = Some(at + chrono::Duration::minutes(3));
    failed.duration_ms = Some(180_000);
    failed.actor_json = actor;
    let mut set = ChildSet::new(failed.run_id.clone(), child_id.clone(), 3);
    set.succeeded = 2;
    set.failed = 1;
    set.created_at = at;
    set.settled_at = Some(at + chrono::Duration::minutes(3));
    let mut failed_child_run_id = String::new();
    for index in 0..3 {
        if index == 1 {
            for attempt in 1..=4 {
                let run = child_run(&failed, &set, &child, index, attempt, RunStatus::Failed);
                failed_child_run_id = run.run_id.clone();
                local.store_run(run);
            }
        } else {
            local.store_run(child_run(
                &failed,
                &set,
                &child,
                index,
                1,
                RunStatus::Success,
            ));
        }
    }
    let reindex_failed_run_id = failed.run_id.clone();
    local.store_run(failed);
    local.child_sets.lock().expect("child sets lock").push(set);

    Ok(FixtureIds {
        reindex_job_id: parent_id,
        reindex_part_job_id: child_id,
        reindex_run_id,
        reindex_failed_run_id,
        reindex_failed_child_run_id: failed_child_run_id,
        ..FixtureIds::default()
    })
}

/// A Run now job that runs one at a time, with a run going since ten minutes ago. A
/// `Queue` job also gets a queued run waiting for the slot.
async fn seed_full_job(
    local: &LocalBackend,
    valence: &Valence,
    name: &str,
    on_busy: OnBusy,
) -> anyhow::Result<String> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    let mut job = Job::new(name, E2E_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Manual;
    job.enabled = true;
    job.script_sig_hash = "e2e-sig".into();
    job.concurrency = 1;
    job.on_busy = on_busy;
    let job_id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let actor_json = coordinator
        .get_job(&job_id)
        .await
        .map(|j| j.actor_json)
        .unwrap_or_default();
    let started = Utc::now() - chrono::Duration::minutes(10);
    let mut going = Run::new(E2E_SCRIPT_NAME.to_string(), started);
    going.job_id = Some(job_id.clone());
    going.status = RunStatus::Running;
    going.started_at = Some(started);
    going.actor_json = actor_json.clone();
    local.store_run(going);
    if on_busy != OnBusy::Skip {
        let mut waiting = Run::new(E2E_SCRIPT_NAME.to_string(), Utc::now());
        waiting.job_id = Some(job_id.clone());
        waiting.status = RunStatus::Queued;
        waiting.actor_json = actor_json;
        local.store_run(waiting);
    }
    Ok(job_id)
}

/// A daily job whose one run, half an hour ago, failed on its only attempt.
async fn seed_failed_once(
    local: &LocalBackend,
    valence: &Valence,
) -> anyhow::Result<(String, String)> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    let mut job = Job::new(E2E_RERUN_JOB_NAME, E2E_PURGE_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Cron;
    job.cron_expr = Some("30 2 * * *".into());
    job.enabled = true;
    job.script_sig_hash = "e2e-sig".into();
    job.params_json = serde_json::json!({"older_than_days": 30});
    let job_id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let actor = coordinator
        .get_job(&job_id)
        .await
        .map(|j| j.actor_json)
        .unwrap_or_default();
    let at = Utc::now() - chrono::Duration::minutes(30);
    let mut run = Run::new(E2E_PURGE_SCRIPT_NAME, at);
    run.job_id = Some(job_id.clone());
    run.status = RunStatus::Failed;
    run.started_at = Some(at);
    run.finished_at = Some(at + chrono::Duration::milliseconds(800));
    run.duration_ms = Some(800);
    run.actor_json = actor;
    run.params_json = serde_json::json!({"older_than_days": 30});
    run.stderr_text = Some("error: connection refused (valence:5432)".into());
    run.error_json = Some(serde_json::json!({ "message": "connection refused: valence" }));
    let run_id = run.run_id.clone();
    local.store_run(run);
    Ok((job_id, run_id))
}

/// A daily purge job: five days that worked, then a run a few minutes ago that failed on
/// its first try and on all three retries (30 s apart). The job's cron is set to that run's
/// minute so the schedule, not a person, started it.
async fn seed_failed_purge(
    local: &LocalBackend,
    valence: &Valence,
) -> anyhow::Result<(String, String)> {
    let coordinator: &dyn ChrononCoordinatorBackend = local;
    use chrono::{Duration, Timelike};

    let now = Utc::now();
    let root_at = (now - Duration::minutes(4))
        .with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(now);
    let mut job = Job::new(E2E_PURGE_JOB_NAME, E2E_PURGE_SCRIPT_NAME);
    job.schedule_kind = ScheduleKind::Cron;
    job.cron_expr = Some(format!("{} {} * * *", root_at.minute(), root_at.hour()));
    job.enabled = true;
    job.concurrency = 1;
    job.script_sig_hash = "e2e-sig".into();
    job.params_json = serde_json::json!({"older_than_days": 30});
    job.retry_policy_json = serde_json::json!({
        "max_attempts": 3,
        "base_delay_ms": 30000_u64,
        "backoff_multiplier": 1.0_f64,
        "max_delay_ms": 30000_u64
    });
    job.next_run_at = Some(root_at + Duration::days(1));
    let job_id = job.job_id.clone();
    coordinator
        .upsert_job_with_valence(valence, job)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let actor = coordinator
        .get_job(&job_id)
        .await
        .map(|j| j.actor_json)
        .unwrap_or_default();

    let make = |at: chrono::DateTime<Utc>, attempt: i32, status: RunStatus| {
        let mut run = Run::new(E2E_PURGE_SCRIPT_NAME, at);
        run.job_id = Some(job_id.clone());
        run.attempt = attempt;
        run.status = status;
        run.started_at = Some(at);
        run.finished_at = Some(at + Duration::milliseconds(1200));
        run.duration_ms = Some(1200);
        run.actor_json = actor.clone();
        run.params_json = serde_json::json!({"older_than_days": 30});
        run
    };
    for back in 1..=5 {
        let mut run = make(root_at - Duration::days(back), 1, RunStatus::Success);
        run.stdout_text = Some("Purged 1,204 expired sessions.".into());
        local.store_run(run);
    }
    let mut root_run_id = String::new();
    for attempt in 1..=4 {
        let mut run = make(
            root_at + Duration::seconds(30 * i64::from(attempt - 1)),
            attempt,
            RunStatus::Failed,
        );
        run.stdout_text = Some("Connecting to the sessions database…".into());
        run.stderr_text = Some("error: connection refused (sessions-db:5432)".into());
        run.error_json = Some(serde_json::json!({
            "message": "connection refused: sessions database"
        }));
        if attempt == 1 {
            root_run_id = run.run_id.clone();
        }
        local.store_run(run);
    }
    Ok((job_id, root_run_id))
}

/// Build shared Valence/Higgs/Chronon once and seed baseline fixtures.
pub async fn init_e2e_valence() {
    if E2E_STATE.get().is_some() {
        return;
    }

    prepare_env();

    let backend: Arc<dyn DatabaseBackend> = Arc::new(InMemoryBackend::new());
    let mut router = DatabaseRouter::new();
    register_backend_logical_names(
        &mut router,
        Arc::clone(&backend),
        gauge::embedded_surreal::EMBEDDED_SURREAL_LOGICAL_NAMES,
        RegisterBackendLogicalNamesOptions {
            register_alias_engine_id: Some(SQLITE_ENGINE_ID),
        },
    );
    router.register(
        router_key(gauge::embedded_surreal::LOGICAL_NAME, SQLITE_ENGINE_ID),
        Arc::clone(&backend),
    );
    let router = Arc::new(router);
    let default_key = router_key(gauge::embedded_surreal::LOGICAL_NAME, MEM_ENGINE_ID);

    let system = Valence::builder()
        .database_router(Arc::clone(&router))
        .default_backend_key(default_key.clone())
        .with_actor(Actor::System {
            operation: "e2e_chronon_host".into(),
        })
        .build()
        .expect("e2e Valence");

    seed_user("admin", true, &system).await;
    seed_user("outsider", true, &system).await;
    seed_user("unverified", false, &system).await;
    seed_profile("admin", "Ada Admin", &system).await;
    seed_user("member", true, &system).await;
    seed_user("kenji", true, &system).await;
    seed_profile("kenji", "Kenji Watanabe", &system).await;
    seed_user("ada", true, &system).await;
    seed_profile("ada", "Ada Mensah", &system).await;
    seed_user("ines", true, &system).await;
    seed_profile("ines", "Ines Okoro", &system).await;
    seed_super_user_with_member(&system, "admin").await;

    sync_permission_manifests(&system, &[chronon_admin_manifest()])
        .await
        .expect("sync ChrononAdmin manifest");

    let admin_ctx = system.with_actor(Actor::User {
        user_id: "admin".to_string(),
    });
    seed_chronon_admins_group(&system).await;
    seed_team(&system).await;
    grant_chronon_admin(&admin_ctx, "unverified").await;
    demote_admin_from_super_user(&system).await;

    let local = Arc::new(LocalBackend::default());
    let chronon_backend: Arc<dyn ChrononCoordinatorBackend> = Arc::clone(&local) as _;
    let registry = Arc::new(e2e_script_registry());

    let fixtures = bootstrap_chronon_fixtures(local.as_ref(), &admin_ctx)
        .await
        .expect("bootstrap chronon fixtures");

    // Host boot: a bundle per script and per existing job, owned by the Chronon admins.
    let script_names: Vec<String> = registry.list().iter().map(|d| d.name.to_string()).collect();
    chronon_app::permissions::ensure_chronon_job_bundles(
        &system,
        &script_names,
        &chronon_backend.list_jobs().await,
        CHRONON_ADMINS_GROUP_ID,
    )
    .await
    .expect("ensure Chronon job bundles");
    // Role changes run as a signed-in owner; admin owns the job through Chronon admins.
    gauge::resource_permissions::set_principal_role(
        &admin_ctx,
        chronon_app::permissions::CHRONON_JOB,
        &fixtures.refused_job_id,
        (gauge::types::PrincipalKind::Group, E2E_TEAM_GROUP_ID),
        gauge::resource_permissions::roles::Role::Run,
    )
    .await
    .expect("team can run the refused-run job");
    // Team ownership for "yours first": Platform ops owns both purges, Media owns the
    // thumbnails job, and Ines can edit it.
    for (job_id, group) in [
        (&fixtures.purge_job_id, E2E_TEAM_GROUP_ID),
        (&fixtures.ops_purge_job_id, E2E_TEAM_GROUP_ID),
        (&fixtures.rerun_job_id, E2E_TEAM_GROUP_ID),
        (&fixtures.thumbnails_job_id, E2E_MEDIA_GROUP_ID),
    ] {
        gauge::resource_permissions::set_principal_role(
            &admin_ctx,
            chronon_app::permissions::CHRONON_JOB,
            job_id,
            (gauge::types::PrincipalKind::Group, group),
            gauge::resource_permissions::roles::Role::Owner,
        )
        .await
        .expect("team owns its job");
    }
    gauge::resource_permissions::set_principal_role(
        &admin_ctx,
        chronon_app::permissions::CHRONON_JOB,
        &fixtures.thumbnails_job_id,
        (gauge::types::PrincipalKind::User, "ines"),
        gauge::resource_permissions::roles::Role::Edit,
    )
    .await
    .expect("Ines can edit the thumbnails job");
    let _ = local.actor_factory.set(RouterValenceFactory::new(
        Arc::clone(&router),
        RouterValenceFactoryConfig::new(default_key.clone())
            .actor_json_policy(external_actor_json_policy()),
    ));

    let factory: Arc<dyn HiggsValenceFactory> = Arc::new(HiggsFactory(RouterValenceFactory::new(
        Arc::clone(&router),
        RouterValenceFactoryConfig::new(default_key.clone())
            .actor_json_policy(external_actor_json_policy()),
    )));
    // Lab host provides Chronon via Leptos `provide_context` (see main.rs).
    // Skip HiggsConfig::chronon to avoid version skew with higgs/chronon.
    let higgs = Arc::new(
        HiggsConfig::builder()
            .valence_factory_arc(factory)
            .build()
            .expect("e2e HiggsConfig"),
    );

    let state = Arc::new(E2eState {
        local,
        router,
        higgs,
        chronon_backend,
        registry,
        default_backend_key: default_key,
        fixtures: Mutex::new(fixtures),
    });
    let _ = E2E_STATE.set(state);
}

fn state() -> Arc<E2eState> {
    E2E_STATE
        .get()
        .expect("init_e2e_valence must run first")
        .clone()
}

pub fn e2e_router() -> Arc<DatabaseRouter> {
    Arc::clone(&state().router)
}

pub fn e2e_higgs_config() -> Arc<HiggsConfig> {
    Arc::clone(&state().higgs)
}

pub fn e2e_chronon_backend() -> Arc<dyn ChrononCoordinatorBackend> {
    Arc::clone(&state().chronon_backend)
}

/// Extra pool the E2E job pool picker offers next to `general`.
pub const E2E_POOL: &str = "e2e-pool-a";

struct E2ePools;

impl chronon_app::ChrononPoolProvider for E2ePools {
    fn pools(&self) -> Vec<chronon_app::ChrononPoolPickRow> {
        vec![
            chronon_app::ChrononPoolPickRow {
                id: "general".to_string(),
                label: "general (default)".to_string(),
                detail: "Pool every worker drains.".to_string(),
            },
            chronon_app::ChrononPoolPickRow {
                id: E2E_POOL.to_string(),
                label: E2E_POOL.to_string(),
                detail: "Pool a host pins dedicated Chronon workers to.".to_string(),
            },
        ]
    }
}

pub fn e2e_pool_provider() -> Arc<dyn chronon_app::ChrononPoolProvider> {
    Arc::new(E2ePools)
}

/// Start every run held in the queue; returns how many started.
pub async fn release_held_runs() -> usize {
    let local = Arc::clone(&state().local);
    local.release_held_runs().await
}

pub fn e2e_registry() -> Arc<ScriptRegistry> {
    Arc::clone(&state().registry)
}

pub fn e2e_fixtures() -> FixtureIds {
    state().fixtures.lock().expect("fixtures").clone()
}

pub fn store_fixtures(fixtures: FixtureIds) {
    *state().fixtures.lock().expect("fixtures") = fixtures;
}

pub fn e2e_system_valence() -> Valence {
    Valence::builder()
        .database_router(e2e_router())
        .default_backend_key(state().default_backend_key.clone())
        .with_actor(Actor::System {
            operation: "e2e_seed".into(),
        })
        .build()
        .expect("system valence")
}

pub fn e2e_admin_valence() -> Valence {
    e2e_system_valence().with_actor(Actor::User {
        user_id: "admin".into(),
    })
}
