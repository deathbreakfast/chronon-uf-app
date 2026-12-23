//! Sharded jobs: the create form's cursor picker and estimate, a sharded run's progress, and
//! one shard run's range and resume point.
//!
//! A sharded job walks a cursor field (such as `Photo.id`) in ranges of `rows_per_shard`
//! values, one shard run per range. Chronon keeps the set's state in a
//! [`ShardSet`](chronon_core::ShardSet) and sums it up as a [`ShardSetSummary`]; the
//! functions here turn those, and the set's runs, into what the pages show.

use std::collections::BTreeMap;

use chronon_core::{
    CursorFieldInfo, CursorOrder, Job as CoreJob, OnShardFailure, Run as CoreRun, RunValues,
    ShardSet, ShardSetSummary, ShardValues, Sharding,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::RunStatus;

/// Most rows a shard can cover.
pub const MAX_ROWS_PER_SHARD: u32 = 1_000_000;

/// Start of the message a save fails with when the cursor field can't be walked. The create
/// and edit forms put the rest of the message on the Cursor field.
pub const CURSOR_ERROR_PREFIX: &str = "Cursor field: ";

/// One cursor field the host registered, as the Cursor field `Select` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorFieldOption {
    /// Field name, such as `Photo.id`.
    pub field: String,
    /// Whether the field is indexed; an unindexed field can't be picked.
    pub indexed: bool,
    /// What the field holds today, for the field's hint. Empty for an unindexed field.
    pub hint: String,
    /// How many cursor values lie between the field's first and last value today, when known.
    pub span: Option<u64>,
}

/// A cursor field as the form lists it.
#[must_use]
pub fn cursor_field_option(info: &CursorFieldInfo) -> CursorFieldOption {
    let bounds = info
        .bounds
        .as_ref()
        .and_then(|(lo, hi)| Some((lo.as_i64()?, hi.as_i64()?)));
    let span = bounds.map(|(lo, hi)| hi.abs_diff(lo).saturating_add(1));
    let hint = if !info.indexed {
        String::new()
    } else if let Some((lo, hi)) = bounds {
        format!(
            "Indexed, never changes. {} runs from {} to about {} today.",
            info.field,
            group_thousands(lo.min(hi)),
            group_thousands(lo.max(hi))
        )
    } else {
        format!("Indexed, never changes. {} has no rows yet.", info.field)
    };
    CursorFieldOption {
        field: info.field.clone(),
        indexed: info.indexed,
        hint,
        span,
    }
}

/// What the Cursor field says when the picked field isn't indexed.
#[must_use]
pub fn not_indexed_text(field: &str) -> String {
    format!(
        "{field} isn't indexed, so every shard would scan the whole table. Pick an indexed field."
    )
}

/// The save error for a cursor field Chronon refused, starting with [`CURSOR_ERROR_PREFIX`].
#[must_use]
pub fn cursor_error_text(field: &str, reason: &str) -> String {
    let message = if reason.contains("indexed") {
        not_indexed_text(field)
    } else if reason.contains("no cursor source") {
        format!("This host can't walk {field}. Pick one of the fields listed.")
    } else {
        format!("{field} can't be walked in shards: {reason}.")
    };
    format!("{CURSOR_ERROR_PREFIX}{message}")
}

/// The Cursor field's message in a save error made by [`cursor_error_text`], if it is one.
#[must_use]
pub fn parse_cursor_error(message: &str) -> Option<String> {
    message
        .find(CURSOR_ERROR_PREFIX)
        .map(|at| message[at + CURSOR_ERROR_PREFIX.len()..].trim().to_string())
}

/// Shards a walk of `span` values makes at `rows` per shard.
#[must_use]
pub fn estimate_shards(span: u64, rows: u32) -> u64 {
    span.div_ceil(u64::from(rows.max(1)))
}

/// The Shards card's estimate, such as `About 120 shards of 5,000 rows. With 4 at once, each
/// shard sees shard.start, shard.end and shard.resume_from.`
#[must_use]
pub fn shard_estimate_text(span: Option<u64>, rows: u32, runs_at_once: u32) -> String {
    let rows_text = group_thousands(i64::from(rows));
    let head = match span {
        Some(0) | None => format!("Shards of {rows_text} rows, as many as the field needs."),
        Some(span) => {
            let n = estimate_shards(span, rows);
            if n == 1 {
                format!("About 1 shard of {rows_text} rows.")
            } else {
                format!(
                    "About {} shards of {rows_text} rows.",
                    group_thousands(i64::try_from(n).unwrap_or(i64::MAX))
                )
            }
        }
    };
    format!(
        "{head} With {runs_at_once} at once, each shard sees shard.start, shard.end and shard.resume_from."
    )
}

/// Rows per shard as typed, or the sentence the field shows.
///
/// # Errors
///
/// When the text isn't a whole number from 1 to [`MAX_ROWS_PER_SHARD`].
pub fn parse_rows_per_shard(text: &str) -> Result<u32, String> {
    match text.trim().parse::<u32>() {
        Ok(n) if (1..=MAX_ROWS_PER_SHARD).contains(&n) => Ok(n),
        _ => Err(format!(
            "Enter a whole number from 1 to {}.",
            group_thousands(i64::from(MAX_ROWS_PER_SHARD))
        )),
    }
}

/// Checkpoint every as typed (0 means the script never checkpoints), or the field's sentence.
///
/// # Errors
///
/// When the text isn't a whole number from 0 to `rows_per_shard`.
pub fn parse_checkpoint_every(text: &str, rows_per_shard: u32) -> Result<u32, String> {
    match text.trim().parse::<u32>() {
        Ok(n) if n <= rows_per_shard => Ok(n),
        _ => Err(format!(
            "Enter a whole number from 0 to {}, the rows per shard.",
            group_thousands(i64::from(rows_per_shard))
        )),
    }
}

/// `Select` value for each [`OnShardFailure`] choice.
#[must_use]
pub const fn on_shard_failure_key(value: OnShardFailure) -> &'static str {
    match value {
        OnShardFailure::Continue => "continue",
        OnShardFailure::PauseAfterRetries => "pause",
        OnShardFailure::Stop => "stop",
    }
}

/// The [`OnShardFailure`] a `Select` value stands for; Pause for anything else.
#[must_use]
pub fn on_shard_failure_from_key(key: &str) -> OnShardFailure {
    match key {
        "continue" => OnShardFailure::Continue,
        "stop" => OnShardFailure::Stop,
        _ => OnShardFailure::PauseAfterRetries,
    }
}

/// Option label for each [`OnShardFailure`] choice.
#[must_use]
pub const fn on_shard_failure_label(value: OnShardFailure) -> &'static str {
    match value {
        OnShardFailure::Continue => "Carry on with the rest",
        OnShardFailure::PauseAfterRetries => "Pause the backfill",
        OnShardFailure::Stop => "Stop the backfill",
    }
}

/// `245500` as `245,500`.
#[must_use]
pub fn group_thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A cursor value as the pages show it: integers grouped, text as is.
#[must_use]
pub fn cursor_value_text(value: &Value) -> String {
    match value {
        Value::Number(n) => n.as_i64().map_or_else(|| n.to_string(), group_thousands),
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `Photo.id ascending, 5,000 rows per shard, 4 at once, a checkpoint every 500 rows.`
#[must_use]
pub fn cursor_line(sharding: &Sharding, runs_at_once: u32) -> String {
    let order = match sharding.cursor.order {
        CursorOrder::Ascending => "ascending",
        CursorOrder::Descending => "descending",
    };
    let checkpoints = if sharding.checkpoint_every == 0 {
        "no checkpoints".to_string()
    } else {
        format!(
            "a checkpoint every {} rows",
            group_thousands(i64::from(sharding.checkpoint_every))
        )
    };
    format!(
        "{} {order}, {} rows per shard, {runs_at_once} at once, {checkpoints}.",
        sharding.cursor.field,
        group_thousands(i64::from(sharding.rows_per_shard))
    )
}

/// `Shard 46 of about 120`, or `Shard 46` while the end isn't known.
#[must_use]
pub fn shard_title(number: u32, total: Option<u32>) -> String {
    total.map_or_else(
        || format!("Shard {number}"),
        |total| format!("Shard {number} of about {total}"),
    )
}

/// Where a sharded run stands, for its Shards card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShardSetView {
    /// The shard set's id.
    pub set_id: String,
    /// The sharded run's id (the set's parent).
    pub run_id: String,
    /// Whether handing out new shards is paused.
    pub paused: bool,
    /// Shards whose latest run succeeded.
    pub done: u32,
    /// Shards running now.
    pub running: u32,
    /// Shards waiting for a slot or a retry.
    pub queued: u32,
    /// Shards that failed after their retries, or were canceled.
    pub failed: u32,
    /// Shards in the whole walk, when the cursor's end is known.
    pub total: Option<u32>,
    /// Share of shards done, from 0 to 1.
    pub progress: f64,
    /// `Shards done, of about 120`.
    pub done_label: String,
    /// `Furthest checkpoint, Photo.id`.
    pub furthest_label: String,
    /// `245,500`, or `None yet`.
    pub furthest_value: String,
    /// `Photo.id ascending, 5,000 rows per shard, 4 at once, a checkpoint every 500 rows.`
    pub cursor_line: String,
    /// Set when a failed shard paused the set: what happened and where it got to.
    pub failed_notice: Option<FailedShardNotice>,
    /// The line under the header while the set is paused.
    pub paused_caption: String,
    /// Whether the reader may pause and resume the set (Edit on the job).
    pub can_pause: bool,
}

/// The warning a sharded run shows when a failed shard paused it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedShardNotice {
    /// `Shard 46 failed, so the backfill paused`.
    pub title: String,
    /// Where it got to and what Resume does.
    pub body: String,
}

/// One shard in a sharded run's table: its latest attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShardRow {
    /// Run id of the shard's latest attempt.
    pub run_id: String,
    /// One-based shard number.
    pub number: u32,
    /// `215,000 to 220,000`.
    pub range: String,
    /// How the latest attempt stands.
    pub result: RunStatus,
    /// Attempts so far.
    pub attempts: u32,
    /// `Photo.id 219,999`, or empty before the first checkpoint.
    pub checkpoint: String,
}

/// A shard run's place in its set, for the shard's own page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShardRunFacts {
    /// `Shard 46 of about 120`.
    pub title: String,
    /// `Shard 46`, for the breadcrumb.
    pub short_title: String,
    /// `backfill-photo-hashes, Photo.id 225,000 to 230,000`.
    pub caption: String,
    /// `Photo.id 225,000 (included) to 230,000 (excluded)`.
    pub range: String,
    /// `Photo.id 227,500`: the last checkpoint, or the range's start before the first one.
    pub resumes_from: String,
    /// `4 of 4, each from the last checkpoint`.
    pub attempts: String,
    /// The sharded run this shard belongs to.
    pub parent_run_id: String,
    /// The sharded run's title, such as `Run at 08:15 today`.
    pub parent_title: String,
}

/// The run values stored on `run`, if it stored any.
fn run_values_of(run: &CoreRun) -> Option<RunValues> {
    serde_json::from_value(run.run_values_json.clone()).ok()
}

/// The shard values of a shard run.
#[must_use]
pub fn shard_values_of(run: &CoreRun) -> Option<ShardValues> {
    run_values_of(run).and_then(|v| v.shard)
}

/// Zero-based shard index of a shard run.
fn shard_index_of(run: &CoreRun) -> Option<u32> {
    shard_values_of(run)
        .map(|s| s.index)
        .or_else(|| run.child_index.and_then(|i| u32::try_from(i).ok()))
}

/// `(start, end)` of shard `index` from the set's geometry, for runs with no shard values.
fn range_from_set(set: &ShardSet, index: u32) -> Option<(Value, Value)> {
    let first = set.first.as_i64()?;
    let rows = i64::from(set.rows_per_shard.max(1));
    let last = set.end.as_ref().and_then(Value::as_i64);
    let descending = last.is_some_and(|l| l < first);
    let offset = i64::from(index) * rows;
    if descending {
        let start = first - offset;
        let end = (start - rows).max(last.unwrap_or(i64::MIN) - 1);
        Some((Value::from(start), Value::from(end)))
    } else {
        let start = first + offset;
        let end = last.map_or(start + rows, |l| (start + rows).min(l + 1));
        Some((Value::from(start), Value::from(end)))
    }
}

/// The checkpoint shard `index` saved, if any.
fn checkpoint_of(set: &ShardSet, index: u32) -> Option<&Value> {
    set.checkpoints_json
        .get(index.to_string())
        .filter(|v| !v.is_null())
}

/// Order of a row in the table: failed first, then running and waiting, then done.
const fn row_rank(status: RunStatus) -> u8 {
    match status {
        RunStatus::Failed | RunStatus::Cancelled | RunStatus::Refused => 0,
        RunStatus::Running => 1,
        RunStatus::Pending => 2,
        RunStatus::Completed => 3,
    }
}

/// One row per shard from a set's runs (retries included), each shard's latest attempt.
///
/// Failed shards come first, then running and waiting ones, then done ones; within
/// each group the furthest shard comes first.
#[must_use]
pub fn fold_shard_runs(runs: &[CoreRun], set: &ShardSet) -> Vec<ShardRow> {
    let mut latest: BTreeMap<u32, &CoreRun> = BTreeMap::new();
    for run in runs {
        if run.child_set_id.as_deref() != Some(set.set_id.as_str()) {
            continue;
        }
        let Some(index) = shard_index_of(run) else {
            continue;
        };
        let newer = latest.get(&index).is_none_or(|prev| {
            (run.attempt, run.scheduled_for, &run.run_id)
                > (prev.attempt, prev.scheduled_for, &prev.run_id)
        });
        if newer {
            latest.insert(index, run);
        }
    }
    let mut rows: Vec<ShardRow> = latest
        .into_iter()
        .map(|(index, run)| {
            let range = shard_values_of(run)
                .map(|s| (s.start, s.end))
                .or_else(|| range_from_set(set, index))
                .map(|(start, end)| {
                    format!(
                        "{} to {}",
                        cursor_value_text(&start),
                        cursor_value_text(&end)
                    )
                })
                .unwrap_or_default();
            let checkpoint = checkpoint_of(set, index)
                .map(|v| format!("{} {}", set.cursor_field, cursor_value_text(v)))
                .unwrap_or_default();
            ShardRow {
                run_id: run.run_id.clone(),
                number: index + 1,
                range,
                result: crate::map::run_status_of(run),
                attempts: u32::try_from(run.attempt.max(1)).unwrap_or(1),
                checkpoint,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        row_rank(a.result)
            .cmp(&row_rank(b.result))
            .then_with(|| b.number.cmp(&a.number))
    });
    rows
}

/// The Shards card for a sharded run: counts, progress, the cursor line and, when a failed
/// shard paused the set, where it got to. `rows` is [`fold_shard_runs`] for the set.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn shard_set_view(
    summary: &ShardSetSummary,
    job: Option<&CoreJob>,
    rows: &[ShardRow],
    can_pause: bool,
) -> ShardSetView {
    let set = &summary.set;
    let field = set.cursor_field.as_str();
    let total = summary.total;
    let progress = match total {
        Some(t) if t > 0 => (f64::from(summary.done) / f64::from(t)).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let done_label = total.map_or_else(
        || "Shards done".to_string(),
        |t| format!("Shards done, of about {t}"),
    );
    let runs_at_once = job.map_or(1, |j| u32::try_from(j.concurrency.max(1)).unwrap_or(1));
    let sharding = job.and_then(|j| j.sharding().ok().flatten());
    let cursor_line = sharding.as_ref().map_or_else(
        || {
            format!(
                "{field}, {} rows per shard.",
                group_thousands(i64::from(set.rows_per_shard))
            )
        },
        |s| cursor_line(s, runs_at_once),
    );
    let failed_notice = if set.paused && summary.failed > 0 {
        rows.iter()
            .find(|r| row_rank(r.result) == 0)
            .map(failed_notice)
    } else {
        None
    };
    ShardSetView {
        set_id: set.set_id.clone(),
        run_id: set.parent_run_id.clone(),
        paused: set.paused,
        done: summary.done,
        running: summary.running,
        queued: summary.queued,
        failed: summary.failed,
        total,
        progress,
        done_label,
        furthest_label: format!("Furthest checkpoint, {field}"),
        furthest_value: summary
            .furthest_checkpoint
            .as_ref()
            .map_or_else(|| "None yet".to_string(), cursor_value_text),
        cursor_line,
        failed_notice,
        paused_caption: if set.paused {
            "Running shards finish; no new ones start until Resume.".to_string()
        } else {
            String::new()
        },
        can_pause,
    }
}

fn failed_notice(row: &ShardRow) -> FailedShardNotice {
    let n = row.number;
    let body = if row.checkpoint.is_empty() {
        format!(
            "It failed before its first checkpoint. Fix the cause, then press Resume: shard {n} starts again from the beginning of its range and the rest carry on."
        )
    } else {
        format!(
            "It got to {}. Fix the cause, then press Resume: shard {n} starts from its checkpoint and the rest carry on.",
            row.checkpoint
        )
    };
    FailedShardNotice {
        title: format!("Shard {n} failed, so the backfill paused"),
        body,
    }
}

/// A shard run's range, resume point and attempts. `None` for a run that isn't a shard.
///
/// `allowed_attempts` is the first try plus the job's retries. `summary` is the set the run
/// belongs to, when it could be read; its checkpoint wins over the one the run started from.
#[must_use]
pub fn shard_run_facts(
    run: &CoreRun,
    summary: Option<&ShardSetSummary>,
    allowed_attempts: u32,
    job_name: &str,
    parent_title: String,
) -> Option<ShardRunFacts> {
    let shard = shard_values_of(run)?;
    let field = shard.cursor_field.as_str();
    let total = shard.count.or_else(|| summary.and_then(|s| s.total));
    let start = cursor_value_text(&shard.start);
    let end = cursor_value_text(&shard.end);
    let resume = summary
        .and_then(|s| checkpoint_of(&s.set, shard.index).cloned())
        .unwrap_or_else(|| shard.resume_from.clone());
    let attempt = u32::try_from(run.attempt.max(1)).unwrap_or(1);
    let allowed = allowed_attempts.max(attempt);
    let attempts = if allowed > 1 {
        format!("{attempt} of {allowed}, each from the last checkpoint")
    } else {
        format!("{attempt} of 1")
    };
    Some(ShardRunFacts {
        title: shard_title(shard.number, total),
        short_title: format!("Shard {}", shard.number),
        caption: format!("{job_name}, {field} {start} to {end}"),
        range: format!("{field} {start} (included) to {end} (excluded)"),
        resumes_from: format!("{field} {}", cursor_value_text(&resume)),
        attempts,
        parent_run_id: run.parent_run_id.clone().unwrap_or_default(),
        parent_title,
    })
}

#[cfg(test)]
#[path = "shards_tests.rs"]
mod tests;
