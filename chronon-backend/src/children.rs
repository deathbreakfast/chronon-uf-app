//! Child sets for the run detail page: a parent run's sets, each child's row, and a child
//! run's parameters with the run values behind them.
//!
//! A child set's runs hold every attempt of every child. [`fold_set_runs`] keeps one row per
//! place in the set (its latest attempt, with the attempts counted), [`summarize_child_set`]
//! counts the set for its progress bar and stat cards, and [`filter_child_rows`] narrows the
//! rows to one result for the children table.

use chronon_core::{
    ChildActor, ChildPolicy, ChildSet, Job as CoreJob, OnChildFailure, ParentWaits, Run as CoreRun,
    RunStatus as CoreRunStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bindings::{binding_of, flatten_run_values, value_text};
use crate::map::run_status_of;
use crate::types::RunStatus;

/// Which child of which parent run a run is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildOf {
    /// The parent run's job.
    pub parent_job_id: String,
    /// That job's name.
    pub parent_job_name: String,
    /// The run that spawned this one.
    pub parent_run_id: String,
    /// The parent run's title, such as `Run at 01:00 today`.
    pub parent_run_title: String,
    /// One-based place in the set.
    pub number: u32,
    /// Children in the set.
    pub count: u32,
    /// The set's id.
    pub set_id: String,
}

impl ChildOf {
    /// `Child 7 of 50`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("Child {} of {}", self.number, self.count)
    }
}

/// One parameter of a run and where its value came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamRow {
    /// Parameter name.
    pub name: String,
    /// The run value it was bound to (`child.index`), or `None` for a fixed value.
    pub from: Option<String>,
    /// The value the run used, as text.
    pub value: String,
}

/// Which children the children table shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildFilter {
    /// Every child.
    #[default]
    All,
    /// Children whose latest attempt worked.
    Done,
    /// Children running now.
    Running,
    /// Children queued for a slot.
    Waiting,
    /// Children whose latest attempt failed, timed out or was stopped.
    Failed,
}

impl ChildFilter {
    /// Every choice, in the order the result filter lists them.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Failed,
        Self::Running,
        Self::Waiting,
        Self::Done,
    ];

    /// The filter's label, such as `Waiting for a slot`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Any result",
            Self::Done => "Completed",
            Self::Running => "Running",
            Self::Waiting => "Waiting for a slot",
            Self::Failed => "Failed",
        }
    }

    /// Stable key for selects and URLs.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Done => "done",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Failed => "failed",
        }
    }

    /// The filter for [`Self::key`]; anything else is [`Self::All`].
    #[must_use]
    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.key() == key)
            .unwrap_or_default()
    }
}

/// What a child's latest attempt is doing, for counting and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChildState {
    Done,
    Running,
    Waiting,
    Failed,
}

/// One child in the children table: its latest attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildRunRow {
    /// Run id of the latest attempt; the row opens it.
    pub run_id: String,
    /// Zero-based place in the set.
    pub index: u32,
    /// `7 of 50`.
    pub label: String,
    /// Result of the latest attempt.
    pub result: RunStatus,
    /// True when the latest attempt is queued for a slot.
    pub waiting: bool,
    /// Attempts that started (0 while the first waits for a slot).
    pub attempts: u32,
    /// When the latest attempt started (RFC 3339), if it has.
    pub started_at: Option<String>,
    /// How long the latest attempt took.
    pub duration_ms: Option<u64>,
    /// The values bound to run values, such as `part 6`.
    pub ran_with: String,
}

/// What `Ran with` shows: the parameters the child job binds to run values, else every one.
fn ran_with(params: &Value, template: Option<&Value>) -> String {
    let Some(map) = params.as_object() else {
        return String::new();
    };
    let bound: Vec<&String> = map
        .keys()
        .filter(|name| {
            template
                .and_then(|t| t.get(name.as_str()))
                .and_then(binding_of)
                .is_some()
        })
        .collect();
    let names: Vec<&String> = if bound.is_empty() {
        map.keys().collect()
    } else {
        bound
    };
    names
        .into_iter()
        .map(|name| format!("{name} {}", value_text(&map[name])))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One row per place in the set, in set order: each child's latest attempt with its attempts
/// counted.
///
/// `runs` are the set's runs (every attempt); `child_job` gives `Ran with` its bound names.
#[must_use]
pub fn fold_set_runs(
    runs: &[CoreRun],
    count: u32,
    child_job: Option<&CoreJob>,
) -> Vec<ChildRunRow> {
    let mut by_index: std::collections::BTreeMap<u32, Vec<&CoreRun>> =
        std::collections::BTreeMap::new();
    for run in runs {
        let Some(index) = run.child_index.and_then(|i| u32::try_from(i).ok()) else {
            continue;
        };
        by_index.entry(index).or_default().push(run);
    }
    let template = child_job.map(|j| &j.params_json);
    by_index
        .into_iter()
        .filter_map(|(index, mut attempts)| {
            attempts.sort_by_key(|r| (r.attempt, r.scheduled_for));
            let latest = *attempts.last()?;
            let started = attempts.iter().filter(|r| r.started_at.is_some()).count();
            Some(ChildRunRow {
                run_id: latest.run_id.clone(),
                index,
                label: format!("{} of {count}", index + 1),
                result: run_status_of(latest),
                waiting: latest.status == CoreRunStatus::Queued,
                attempts: u32::try_from(started).unwrap_or(u32::MAX),
                started_at: latest.started_at.map(|t| t.to_rfc3339()),
                duration_ms: latest.duration_ms.and_then(|d| u64::try_from(d).ok()),
                ran_with: ran_with(&latest.params_json, template),
            })
        })
        .collect()
}

const fn row_state(row: &ChildRunRow) -> ChildState {
    match row.result {
        RunStatus::Completed => ChildState::Done,
        RunStatus::Pending if row.waiting => ChildState::Waiting,
        RunStatus::Running | RunStatus::Pending => ChildState::Running,
        RunStatus::Failed | RunStatus::Cancelled | RunStatus::Refused => ChildState::Failed,
    }
}

/// The rows `filter` keeps.
pub fn filter_child_rows(rows: &mut Vec<ChildRunRow>, filter: ChildFilter) {
    let keep = match filter {
        ChildFilter::All => return,
        ChildFilter::Done => ChildState::Done,
        ChildFilter::Running => ChildState::Running,
        ChildFilter::Waiting => ChildState::Waiting,
        ChildFilter::Failed => ChildState::Failed,
    };
    rows.retain(|row| row_state(row) == keep);
}

/// The Then card's line for one set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThenLine {
    /// The job that runs after the set.
    pub job_id: String,
    /// Its name.
    pub job_name: String,
    /// Its run for this parent run, once it started.
    pub run_id: Option<String>,
    /// When that run started (RFC 3339).
    pub started_at: Option<String>,
    /// The sentence, such as `reindex-report starts once all 50 children finish.`
    pub text: String,
}

/// One child set as the Children card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildSetSummary {
    /// The set's id.
    pub set_id: String,
    /// The child job.
    pub child_job_id: String,
    /// The child job's name (its id when the job is gone).
    pub child_job_name: String,
    /// Children in the set.
    pub count: u32,
    /// Children that worked.
    pub done: u32,
    /// Children running now.
    pub running: u32,
    /// Children queued for a slot.
    pub waiting: u32,
    /// Children that failed after their retries.
    pub failed: u32,
    /// When every child finished (RFC 3339).
    pub settled_at: Option<String>,
    /// `23 of 50 done.`, or for a settled set what happened, such as `Child 7 failed all 4
    /// attempts; the rest carried on, as the job says.`
    pub progress_line: String,
    /// `reindex-search-part runs 5 at once; the rest wait for a slot.`
    pub slots_line: String,
    /// The child job's edit form.
    pub edit_href: String,
    /// What runs after the set, when the child job names one.
    pub then: Option<ThenLine>,
}

impl ChildSetSummary {
    /// Finished children over the set's size, 0.0 to 1.0.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn progress(&self) -> f64 {
        if self.count == 0 {
            return 0.0;
        }
        f64::from(self.done + self.failed).min(f64::from(self.count)) / f64::from(self.count)
    }
}

const fn failure_words(policy: &ChildPolicy) -> &'static str {
    match policy.on_child_failure {
        OnChildFailure::Continue => "the rest carried on, as the job says.",
        OnChildFailure::StopSiblings => {
            "the rest were stopped and the parent failed, as the job says."
        }
        OnChildFailure::FailParent => "the rest finished, then the parent failed, as the job says.",
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Counts one set for the Children card. `rows` are the set's rows from [`fold_set_runs`];
/// `then_job` and `then_run` fill the Then line when the child job names a job to run after.
#[must_use]
pub fn summarize_child_set(
    set: &ChildSet,
    rows: &[ChildRunRow],
    child_job: Option<&CoreJob>,
    then_job: Option<&CoreJob>,
    then_run: Option<&CoreRun>,
) -> ChildSetSummary {
    let count_of = |state: ChildState| {
        u32::try_from(rows.iter().filter(|r| row_state(r) == state).count()).unwrap_or(0)
    };
    let running = count_of(ChildState::Running);
    let waiting = count_of(ChildState::Waiting);
    let done = set.succeeded.max(count_of(ChildState::Done));
    let failed = set.failed.max(count_of(ChildState::Failed));
    let policy = child_job.map(CoreJob::child_policy).unwrap_or_default();
    let child_job_name = child_job.map_or_else(|| set.child_job_id.clone(), |j| j.job_name.clone());

    let progress_line = if set.settled_at.is_none() {
        format!("{done} of {} done.", set.count)
    } else if failed == 0 {
        format!("All {} children worked.", set.count)
    } else {
        let failed_rows: Vec<&ChildRunRow> = rows
            .iter()
            .filter(|r| row_state(r) == ChildState::Failed)
            .collect();
        let who = match failed_rows.as_slice() {
            [one] if one.attempts > 1 => format!(
                "Child {} failed all {} attempts",
                one.index + 1,
                one.attempts
            ),
            [one] => format!("Child {} failed", one.index + 1),
            _ => format!("{} failed", plural(failed, "child", "children")),
        };
        format!("{who}; {}", failure_words(&policy))
    };

    let limit = child_job.map_or(1, |j| j.concurrency.max(1));
    let slots_line = format!("{child_job_name} runs {limit} at once; the rest wait for a slot.");

    let then = then_job.map(|job| {
        let text = match (then_run, set.settled_at) {
            (Some(run), _) => format!(
                "{} ran after the set ({}). It got the set's counts: {done} done, {failed} failed.",
                job.job_name,
                crate::map::run_status_label(run_status_of(run))
            ),
            (None, Some(_)) => format!("{} hasn't started yet.", job.job_name),
            (None, None) => {
                if policy.parent_waits == ParentWaits::Never {
                    format!(
                        "{} starts once all {} children finish. The parent doesn't wait for them.",
                        job.job_name, set.count
                    )
                } else {
                    format!(
                        "{} starts once all {} children finish.",
                        job.job_name, set.count
                    )
                }
            }
        };
        ThenLine {
            job_id: job.job_id.clone(),
            job_name: job.job_name.clone(),
            run_id: then_run.map(|r| r.run_id.clone()),
            started_at: then_run.and_then(|r| r.started_at).map(|t| t.to_rfc3339()),
            text,
        }
    });

    ChildSetSummary {
        set_id: set.set_id.clone(),
        child_job_id: set.child_job_id.clone(),
        child_job_name,
        count: set.count,
        done,
        running,
        waiting,
        failed,
        settled_at: set.settled_at.map(|t| t.to_rfc3339()),
        progress_line,
        slots_line,
        edit_href: format!("{}?edit=1", crate::chronon_job_path(&set.child_job_id)),
        then,
    }
}

/// Each parameter a child run used, with the run value its job bound it to.
///
/// `template` is the child job's stored params; `resolved` is what the run got.
#[must_use]
pub fn param_rows(template: Option<&Value>, resolved: &Value) -> Vec<ParamRow> {
    let Some(map) = resolved.as_object() else {
        return Vec::new();
    };
    map.iter()
        .map(|(name, value)| ParamRow {
            name: name.clone(),
            from: template
                .and_then(|t| t.get(name.as_str()))
                .and_then(binding_of),
            value: value_text(value),
        })
        .collect()
}

/// A run's values as `(name, text)` pairs in name order, for the run values list.
#[must_use]
pub fn run_value_rows(run_values: &Value) -> Vec<(String, String)> {
    flatten_run_values(run_values)
        .into_iter()
        .map(|(name, value)| (name, value_text(&value)))
        .collect()
}

/// A run's outputs as `(key, text)` pairs.
#[must_use]
pub fn output_rows(outputs: &Value) -> Vec<(String, String)> {
    outputs
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value_text(value)))
                .collect()
        })
        .unwrap_or_default()
}

/// `Each child runs as` in words: `The parent's actor`, `The actor in each child's item`, or
/// `A service user (…)`.
#[must_use]
pub fn child_actor_words(actor: &ChildActor) -> String {
    match actor {
        ChildActor::Inherit => "The parent's actor".to_string(),
        ChildActor::FromItem(field) => format!("The actor in each child's item ({field})"),
        ChildActor::ServiceUser(id) => format!("A service user ({id})"),
    }
}

/// `Runs as` for a child run: who the policy says, and the actor the run holds.
#[must_use]
pub fn child_runs_as(policy: &ChildPolicy, actor_json: &Value) -> String {
    let who = crate::schedule::actor_label(actor_json);
    match &policy.actor {
        ChildActor::Inherit => format!("The parent's actor ({who})"),
        ChildActor::FromItem(_) => format!("The actor in its item ({who})"),
        ChildActor::ServiceUser(_) => format!("A service user ({who})"),
    }
}

/// The set and place of a child run, read from its run values (`child.number`,
/// `child.count`), falling back to its stored index.
#[must_use]
pub fn child_place(run: &CoreRun) -> Option<(u32, u32)> {
    let values = &run.run_values_json;
    let child = values.get("child");
    let number = child
        .and_then(|c| c.get("number"))
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| {
            run.child_index
                .and_then(|i| u32::try_from(i).ok())
                .map(|i| i + 1)
        })?;
    let count = child
        .and_then(|c| c.get("count"))
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(number);
    Some((number, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};
    use serde_json::json;

    fn child_job() -> CoreJob {
        let mut job = CoreJob::new("reindex-part", "reindex_part");
        job.params_json =
            json!({"part": "{child.index}", "parts": "{child.count}", "batch_size": 500});
        job.concurrency = 5;
        job
    }

    fn child_run(set: &ChildSet, index: i32, attempt: i32, status: CoreRunStatus) -> CoreRun {
        let at = Utc::now() + Duration::seconds(i64::from(index));
        let mut run = CoreRun::new("reindex_part", at);
        run.child_set_id = Some(set.set_id.clone());
        run.child_index = Some(index);
        run.attempt = attempt;
        run.status = status;
        if status != CoreRunStatus::Queued {
            run.started_at = Some(at);
        }
        run.params_json = json!({"part": index, "parts": set.count, "batch_size": 500});
        run
    }

    #[test]
    fn fold_keeps_the_latest_attempt_per_child() {
        let set = ChildSet::new("parent", "child", 3);
        let runs = vec![
            child_run(&set, 0, 1, CoreRunStatus::Success),
            child_run(&set, 1, 1, CoreRunStatus::Failed),
            child_run(&set, 1, 2, CoreRunStatus::Failed),
            child_run(&set, 2, 1, CoreRunStatus::Queued),
        ];
        let rows = fold_set_runs(&runs, 3, Some(&child_job()));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].label, "2 of 3");
        assert_eq!(rows[1].attempts, 2);
        assert_eq!(rows[1].result, RunStatus::Failed);
        assert_eq!(rows[1].run_id, runs[2].run_id);
        assert_eq!(rows[1].ran_with, "part 1, parts 3");
        assert!(rows[2].waiting);
        assert_eq!(rows[2].attempts, 0);
    }

    #[test]
    fn ran_with_lists_every_param_when_none_is_bound() {
        assert_eq!(ran_with(&json!({"a": 1, "b": "x"}), None), "a 1, b x");
        assert_eq!(ran_with(&json!(null), None), "");
    }

    #[test]
    fn filter_narrows_to_one_result() {
        let set = ChildSet::new("parent", "child", 4);
        let runs = vec![
            child_run(&set, 0, 1, CoreRunStatus::Success),
            child_run(&set, 1, 1, CoreRunStatus::Running),
            child_run(&set, 2, 1, CoreRunStatus::Queued),
            child_run(&set, 3, 1, CoreRunStatus::Timeout),
        ];
        let all = fold_set_runs(&runs, 4, None);
        for (filter, index) in [
            (ChildFilter::Done, 0),
            (ChildFilter::Running, 1),
            (ChildFilter::Waiting, 2),
            (ChildFilter::Failed, 3),
        ] {
            let mut rows = all.clone();
            filter_child_rows(&mut rows, filter);
            assert_eq!(rows.len(), 1, "{filter:?}");
            assert_eq!(rows[0].index, index);
        }
        let mut rows = all;
        filter_child_rows(&mut rows, ChildFilter::All);
        assert_eq!(rows.len(), 4);
        assert_eq!(ChildFilter::parse("waiting"), ChildFilter::Waiting);
        assert_eq!(ChildFilter::parse("nope"), ChildFilter::All);
    }

    #[test]
    fn running_set_counts_and_says_how_far_it_got() {
        let mut set = ChildSet::new("parent", "child", 4);
        set.succeeded = 1;
        let runs = vec![
            child_run(&set, 0, 1, CoreRunStatus::Success),
            child_run(&set, 1, 1, CoreRunStatus::Running),
            child_run(&set, 2, 1, CoreRunStatus::Queued),
            child_run(&set, 3, 1, CoreRunStatus::Queued),
        ];
        let job = child_job();
        let mut then = CoreJob::new("reindex-report", "report");
        then.job_id = "then-1".into();
        let rows = fold_set_runs(&runs, 4, Some(&job));
        let summary = summarize_child_set(&set, &rows, Some(&job), Some(&then), None);
        assert_eq!(
            (
                summary.done,
                summary.running,
                summary.waiting,
                summary.failed
            ),
            (1, 1, 2, 0)
        );
        assert_eq!(summary.progress_line, "1 of 4 done.");
        assert_eq!(
            summary.slots_line,
            "reindex-part runs 5 at once; the rest wait for a slot."
        );
        assert!((summary.progress() - 0.25).abs() < f64::EPSILON);
        assert_eq!(
            summary.then.unwrap().text,
            "reindex-report starts once all 4 children finish."
        );
        assert!(summary.edit_href.ends_with("?edit=1"));
    }

    #[test]
    fn settled_set_names_the_failed_child_and_the_rule() {
        let mut set = ChildSet::new("parent", "child", 3);
        set.succeeded = 2;
        set.failed = 1;
        set.settled_at = Some(Utc::now());
        let mut runs = vec![
            child_run(&set, 0, 1, CoreRunStatus::Success),
            child_run(&set, 2, 1, CoreRunStatus::Success),
        ];
        for attempt in 1..=4 {
            runs.push(child_run(&set, 1, attempt, CoreRunStatus::Failed));
        }
        let job = child_job();
        let rows = fold_set_runs(&runs, 3, Some(&job));
        let then = CoreJob::new("reindex-report", "report");
        let mut then_run = CoreRun::new("report", Utc::now());
        then_run.status = CoreRunStatus::Success;
        let summary = summarize_child_set(&set, &rows, Some(&job), Some(&then), Some(&then_run));
        assert_eq!(
            summary.progress_line,
            "Child 2 failed all 4 attempts; the rest carried on, as the job says."
        );
        assert_eq!(
            summary.then.unwrap().text,
            "reindex-report ran after the set (completed). It got the set's counts: 2 done, 1 failed."
        );
    }

    #[test]
    fn settled_set_with_no_failures_and_stop_rule() {
        let mut set = ChildSet::new("parent", "child", 2);
        set.succeeded = 2;
        set.settled_at = Some(Utc::now());
        let summary = summarize_child_set(&set, &[], None, None, None);
        assert_eq!(summary.progress_line, "All 2 children worked.");
        assert_eq!(summary.child_job_name, "child");
        let policy = ChildPolicy {
            on_child_failure: OnChildFailure::StopSiblings,
            ..Default::default()
        };
        assert!(failure_words(&policy).contains("stopped"));
    }

    #[test]
    fn param_rows_say_where_each_value_came_from() {
        let job = child_job();
        let rows = param_rows(
            Some(&job.params_json),
            &json!({"part": 6, "parts": 50, "batch_size": 500}),
        );
        let part = rows.iter().find(|r| r.name == "part").unwrap();
        assert_eq!(part.from.as_deref(), Some("child.index"));
        assert_eq!(part.value, "6");
        let batch = rows.iter().find(|r| r.name == "batch_size").unwrap();
        assert_eq!(batch.from, None);
        assert_eq!(param_rows(None, &json!(null)), Vec::new());
    }

    #[test]
    fn child_place_reads_run_values_then_index() {
        let mut run = CoreRun::new("s", Utc::now());
        run.run_values_json = json!({"child": {"index": 6, "number": 7, "count": 50}});
        assert_eq!(child_place(&run), Some((7, 50)));
        let mut bare = CoreRun::new("s", Utc::now());
        bare.child_index = Some(2);
        assert_eq!(child_place(&bare), Some((3, 3)));
        assert_eq!(child_place(&CoreRun::new("s", Utc::now())), None);
    }

    #[test]
    fn runs_as_and_output_rows() {
        let actor = json!({"User": {"user_id": "admin"}});
        assert_eq!(
            child_runs_as(&ChildPolicy::default(), &actor),
            "The parent's actor (admin)"
        );
        assert_eq!(
            child_actor_words(&ChildActor::ServiceUser("svc".into())),
            "A service user (svc)"
        );
        assert_eq!(
            output_rows(&json!({"parts": 50})),
            vec![("parts".to_string(), "50".to_string())]
        );
        assert_eq!(
            run_value_rows(&json!({"child": {"index": 6}})),
            vec![("child.index".to_string(), "6".to_string())]
        );
    }
}
