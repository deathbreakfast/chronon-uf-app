//! Parameters bound to run values: `{name}` templates in a job's params.
//!
//! A child job's parameter can hold a fixed value or a run value such as `{child.index}`.
//! Chronon fills the run value in when it creates each child run. These helpers write and read
//! those templates for the job forms, check them with Chronon's own [`Template::check`], turn a
//! refused name into a field error with the likely name, group the run value catalog for the
//! Run values drawer, and preview what one child would get.
//!
//! [`Template::check`]: chronon_core::Template::check

use std::collections::BTreeMap;

use chronon_core::template::RUN_VALUE_NAMES;
use chronon_core::{ChrononError, JobShape, Template, TemplateErrorReason};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Prefix of a run value error's text, so the form can put it back on its field.
pub const TEMPLATE_ERROR_PREFIX: &str = "Run value error in ";

/// The child the forms preview: child 7 (index 6) of the set.
pub const PREVIEW_CHILD_INDEX: u32 = 6;

/// Set size the preview uses when the parent has never spawned.
pub const PREVIEW_DEFAULT_COUNT: u32 = 50;

/// `{name}`: the params value that binds a parameter to the run value `name`.
#[must_use]
pub fn run_value_template(name: &str) -> String {
    format!("{{{}}}", name.trim())
}

/// The run value a params value is bound to, when the value is exactly one `{name}`.
///
/// `"{child.index}"` gives `child.index`; `"part-{child.index}"`, `"{{x}}"` and non-strings give
/// `None`.
#[must_use]
pub fn binding_of(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let valid = !inner.is_empty()
        && inner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '<' | '>'));
    valid.then(|| inner.to_string())
}

/// A run value name the forms can't save, with the sentence its field shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateFieldError {
    /// Top-level parameter the name sits in (`part` for `part` or `part.from`).
    pub param: String,
    /// The run value name as written.
    pub name: String,
    /// The field's sentence, such as `There's no run value called child.total. Did you mean
    /// child.count?`
    pub message: String,
}

impl TemplateFieldError {
    /// The error as server text: [`TEMPLATE_ERROR_PREFIX`], the parameter, then the sentence.
    #[must_use]
    pub fn to_server_text(&self) -> String {
        format!("{TEMPLATE_ERROR_PREFIX}{}: {}", self.param, self.message)
    }

    /// Reads [`Self::to_server_text`] back out of a server error's text, wherever it sits.
    /// Returns the parameter and the sentence.
    #[must_use]
    pub fn parse_server_text(text: &str) -> Option<(String, String)> {
        let start = text.find(TEMPLATE_ERROR_PREFIX)? + TEMPLATE_ERROR_PREFIX.len();
        let rest = &text[start..];
        let (param, message) = rest.split_once(": ")?;
        Some((param.to_string(), message.to_string()))
    }
}

/// Concrete names a person can pick: every catalog name without a `<…>` key part, except
/// `run.started_at` (code only) and the shard names (sharded jobs aren't set up here).
#[must_use]
pub fn pickable_run_values() -> Vec<&'static str> {
    RUN_VALUE_NAMES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !name.contains('<') && *name != "run.started_at")
        .filter(|name| !name.starts_with("shard."))
        .collect()
}

/// The pickable name closest to `name`, when it's close enough to be a likely typo.
///
/// # Examples
///
/// ```
/// assert_eq!(chronon_backend::likely_run_value("child.total").as_deref(), Some("child.count"));
/// assert_eq!(chronon_backend::likely_run_value("child.idx").as_deref(), Some("child.index"));
/// assert_eq!(chronon_backend::likely_run_value("weather"), None);
/// ```
#[must_use]
pub fn likely_run_value(name: &str) -> Option<String> {
    let name = name.trim();
    let (namespace, _) = name.split_once('.').unwrap_or((name, ""));
    let best = pickable_run_values()
        .into_iter()
        .map(|known| {
            // Same namespace counts for a lot: `child.total` is about the set.
            let known_namespace = known.split('.').next().unwrap_or_default();
            let mut distance = edit_distance(name, known);
            if known_namespace == namespace {
                distance = distance.saturating_sub(2);
            }
            (distance, known)
        })
        .min_by_key(|(distance, _)| *distance)?;
    let limit = (name.len() / 2).max(2);
    (best.0 <= limit).then(|| best.1.to_string())
}

/// Levenshtein distance over chars.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

fn top_param(path: &str) -> String {
    path.split('.').next().unwrap_or(path).to_string()
}

fn field_error(param: &str, name: &str, reason: TemplateErrorReason) -> TemplateFieldError {
    let message = match reason {
        TemplateErrorReason::Unknown => likely_run_value(name).map_or_else(
            || {
                format!(
                    "There's no run value called {name}. Open Run values to see the names you can use."
                )
            },
            |likely| format!("There's no run value called {name}. Did you mean {likely}?"),
        ),
        TemplateErrorReason::NotForShape => {
            let needs = if name.starts_with("shard.") {
                "sharded jobs"
            } else {
                "jobs a parent job spawns"
            };
            format!("{name} is only there for {needs}.")
        }
        TemplateErrorReason::Malformed => {
            format!("Write a run value as {{name}}, such as {{child.index}}. {name} isn't one.")
        }
        TemplateErrorReason::Missing | TemplateErrorReason::WrongType => {
            format!("{name} can't fill this parameter.")
        }
    };
    TemplateFieldError {
        param: top_param(param),
        name: name.to_string(),
        message,
    }
}

/// Checks a job's params against the run values its runs will have, as Chronon does when it
/// creates a run.
///
/// `child` is true for a job a parent spawns (`child.*` and `parent.*` exist).
///
/// # Errors
///
/// The first refused name as a [`TemplateFieldError`] for its field.
///
/// # Examples
///
/// ```
/// use serde_json::json;
///
/// assert!(chronon_backend::check_job_params(&json!({"part": "{child.index}"}), true).is_ok());
/// let err = chronon_backend::check_job_params(&json!({"parts": "{child.total}"}), true).unwrap_err();
/// assert_eq!(err.param, "parts");
/// assert!(err.message.contains("Did you mean child.count?"));
/// ```
pub fn check_job_params(params: &Value, child: bool) -> Result<(), TemplateFieldError> {
    let shape = JobShape {
        child,
        sharded: false,
    };
    let checked = Template::parse(params).and_then(|template| template.check(shape));
    match checked {
        Ok(()) => Ok(()),
        Err(ChrononError::Template {
            param,
            name,
            reason,
            ..
        }) => Err(field_error(&param, &name, reason)),
        Err(other) => Err(TemplateFieldError {
            param: String::new(),
            name: String::new(),
            message: other.to_string(),
        }),
    }
}

/// One namespace of the Run values drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunValueGroup {
    /// Heading, such as `Its place in the set`.
    pub title: String,
    /// Names in catalog order, each with what it means.
    pub names: Vec<(String, String)>,
}

/// The catalog in the drawer's namespaces: This run, Its job, The parent run, Its place in the
/// set, The tree. Shard names are left out.
#[must_use]
pub fn run_value_groups() -> Vec<RunValueGroup> {
    type Belongs = fn(&str) -> bool;
    let groups: [(&str, Belongs); 5] = [
        ("This run", |n| n.starts_with("run.")),
        ("Its job", |n| n.starts_with("job.") || n == "script.name"),
        ("The parent run", |n| n.starts_with("parent.")),
        ("Its place in the set", |n| n.starts_with("child.")),
        ("The tree", |n| n.starts_with("root.") || n == "depth"),
    ];
    groups
        .iter()
        .map(|(title, belongs)| RunValueGroup {
            title: (*title).to_string(),
            names: RUN_VALUE_NAMES
                .iter()
                .filter(|(name, _)| belongs(name))
                .map(|(name, meaning)| ((*name).to_string(), (*meaning).to_string()))
                .collect(),
        })
        .collect()
}

/// A run value as text for tables and hints: strings as they are, other JSON as JSON.
#[must_use]
pub fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "none".to_string(),
        other => other.to_string(),
    }
}

/// A stored run's values (`Run::run_values_json`) as dotted names, in name order.
///
/// Objects are walked to their leaves, so `parent.params.since` and `child.item.user.id` come
/// out as names; arrays and leaves are kept whole. Nulls are left out.
#[must_use]
pub fn flatten_run_values(values: &Value) -> BTreeMap<String, Value> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeMap<String, Value>) {
        match value {
            Value::Object(map) if !map.is_empty() => {
                for (key, inner) in map {
                    let name = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    walk(&name, inner, out);
                }
            }
            Value::Null => {}
            Value::Object(_) if prefix.is_empty() => {}
            other => {
                out.insert(prefix.to_string(), other.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk("", values, &mut out);
    out
}

/// What the forms know about a parent job's last run, for the "Child 7 of 50 gets …" hints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentRunSample {
    /// The parent run's own values (`Run::run_values_json`).
    pub run_values: Value,
    /// The parent run's resolved params.
    pub params: Value,
    /// What the parent published with `set_output`.
    pub outputs: Value,
    /// Children in the parent run's newest set, when it spawned one.
    pub child_count: Option<u32>,
}

/// One job the child job form offers as a parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentJobOption {
    /// The job's id.
    pub job_id: String,
    /// The job's name.
    pub job_name: String,
    /// Its schedule in words, such as `Every day at 01:00 UTC`.
    pub schedule_text: String,
    /// `Its last run spawned 50.`, when its newest run spawned a set.
    pub spawned_line: Option<String>,
    /// True for a Run now or child job: the only kinds Chronon starts as a set's Then run.
    pub on_demand: bool,
    /// Its newest run, for the "Child 7 of 50 gets …" hints.
    pub last_run: Option<ParentRunSample>,
}

/// The run values child 7 of the parent's set would have, from the parent's last run.
///
/// The child's own `run.*` and `job.*` don't exist until it's created, so they're left out;
/// `{name}` for those previews as nothing.
#[must_use]
pub fn preview_child_values(sample: &ParentRunSample) -> BTreeMap<String, Value> {
    let parent = flatten_run_values(&sample.run_values);
    let get = |name: &str| parent.get(name).cloned();
    let count = sample.child_count.unwrap_or(PREVIEW_DEFAULT_COUNT).max(1);
    let index = PREVIEW_CHILD_INDEX.min(count - 1);
    let mut out = BTreeMap::new();
    out.insert("child.index".to_string(), Value::from(index));
    out.insert("child.number".to_string(), Value::from(index + 1));
    out.insert("child.count".to_string(), Value::from(count));
    for (to, from) in [
        ("parent.run_id", "run.id"),
        ("parent.job_id", "job.id"),
        ("parent.job_name", "job.name"),
        ("parent.attempt", "run.attempt"),
        ("parent.scheduled_for", "run.scheduled_for"),
        ("root.run_id", "root.run_id"),
        ("root.job_name", "root.job_name"),
    ] {
        if let Some(value) = get(from) {
            out.insert(to.to_string(), value);
        }
    }
    let depth = get("depth").and_then(|d| d.as_u64()).unwrap_or(0);
    out.insert("depth".to_string(), Value::from(depth + 1));
    for (prefix, source) in [
        ("parent.params", &sample.params),
        ("parent.output", &sample.outputs),
    ] {
        for (name, value) in flatten_run_values(source) {
            out.insert(format!("{prefix}.{name}"), value);
        }
    }
    out
}

/// `Child 7 of 50`: the preview child's label.
#[must_use]
pub fn preview_child_label(sample: &ParentRunSample) -> String {
    let count = sample.child_count.unwrap_or(PREVIEW_DEFAULT_COUNT).max(1);
    let index = PREVIEW_CHILD_INDEX.min(count - 1);
    format!("Child {} of {count}", index + 1)
}

/// The value the preview child gets for run value `name`, as text.
#[must_use]
pub fn preview_value(values: &BTreeMap<String, Value>, name: &str) -> Option<String> {
    values.get(name.trim()).map(value_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn binding_reads_only_a_whole_placeholder() {
        assert_eq!(
            binding_of(&json!("{child.index}")).as_deref(),
            Some("child.index")
        );
        assert_eq!(binding_of(&json!("part-{child.index}")), None);
        assert_eq!(binding_of(&json!("{{x}}")), None);
        assert_eq!(binding_of(&json!(6)), None);
        assert_eq!(binding_of(&json!("{}")), None);
        assert_eq!(run_value_template(" child.count "), "{child.count}");
    }

    #[test]
    fn unknown_name_names_the_likely_one() {
        let err = check_job_params(&json!({"part": "{child.idx}"}), true).unwrap_err();
        assert_eq!(err.param, "part");
        assert_eq!(err.name, "child.idx");
        assert_eq!(
            err.message,
            "There's no run value called child.idx. Did you mean child.index?"
        );
    }

    #[test]
    fn unknown_name_far_from_any_has_no_guess() {
        let err = check_job_params(&json!({"p": "{weather.today}"}), true).unwrap_err();
        assert!(err.message.contains("Open Run values"), "{}", err.message);
    }

    #[test]
    fn child_names_are_refused_on_a_job_nobody_spawns() {
        let err = check_job_params(&json!({"part": "{child.index}"}), false).unwrap_err();
        assert_eq!(
            err.message,
            "child.index is only there for jobs a parent job spawns."
        );
        assert!(check_job_params(&json!({"tag": "{job.name}"}), false).is_ok());
    }

    #[test]
    fn nested_param_reports_its_top_field_and_malformed_is_caught() {
        let err = check_job_params(&json!({"range": {"from": "{child.nope}"}}), true).unwrap_err();
        assert_eq!(err.param, "range");
        let bad = check_job_params(&json!({"part": "{child.index"}), true).unwrap_err();
        assert_eq!(bad.param, "part");
        assert!(bad.message.starts_with("Write a run value as"));
    }

    #[test]
    fn server_text_round_trips_through_a_wrapper() {
        let err = check_job_params(&json!({"parts": "{child.total}"}), true).unwrap_err();
        let wrapped = format!("error running server function: {}", err.to_server_text());
        let (param, message) = TemplateFieldError::parse_server_text(&wrapped).unwrap();
        assert_eq!(param, "parts");
        assert_eq!(
            message,
            "There's no run value called child.total. Did you mean child.count?"
        );
        assert_eq!(TemplateFieldError::parse_server_text("Busy"), None);
    }

    #[test]
    fn groups_cover_five_namespaces_without_shards() {
        let groups = run_value_groups();
        let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "This run",
                "Its job",
                "The parent run",
                "Its place in the set",
                "The tree"
            ]
        );
        assert!(groups[3].names.iter().any(|(n, _)| n == "child.index"));
        assert!(groups
            .iter()
            .flat_map(|g| &g.names)
            .all(|(n, _)| !n.starts_with("shard.")));
        assert!(!pickable_run_values().contains(&"run.started_at"));
    }

    #[test]
    fn flatten_walks_objects_and_drops_nulls() {
        let flat = flatten_run_values(&json!({
            "run": {"id": "r1", "attempt": 1},
            "child": {"index": 6, "key": null, "item": {"user": {"id": 9}}},
            "depth": 1,
            "tags": [1, 2]
        }));
        assert_eq!(flat["run.id"], json!("r1"));
        assert_eq!(flat["child.item.user.id"], json!(9));
        assert_eq!(flat["tags"], json!([1, 2]));
        assert!(!flat.contains_key("child.key"));
    }

    #[test]
    fn preview_fills_child_seven_from_the_parents_last_run() {
        let sample = ParentRunSample {
            run_values: json!({"run": {"id": "p1", "attempt": 1}, "job": {"name": "reindex"}, "root": {"run_id": "p1"}, "depth": 0}),
            params: json!({}),
            outputs: json!({"snapshot_at": "2026-10-27T01:00:02Z"}),
            child_count: Some(50),
        };
        let values = preview_child_values(&sample);
        assert_eq!(preview_value(&values, "child.index").as_deref(), Some("6"));
        assert_eq!(preview_value(&values, "child.count").as_deref(), Some("50"));
        assert_eq!(
            preview_value(&values, "parent.output.snapshot_at").as_deref(),
            Some("2026-10-27T01:00:02Z")
        );
        assert_eq!(
            preview_value(&values, "parent.job_name").as_deref(),
            Some("reindex")
        );
        assert_eq!(preview_value(&values, "depth").as_deref(), Some("1"));
        assert_eq!(preview_value(&values, "run.id"), None);
        assert_eq!(preview_child_label(&sample), "Child 7 of 50");
    }

    #[test]
    fn preview_of_a_small_set_uses_its_last_child() {
        let sample = ParentRunSample {
            child_count: Some(3),
            ..Default::default()
        };
        let values = preview_child_values(&sample);
        assert_eq!(preview_value(&values, "child.index").as_deref(), Some("2"));
        assert_eq!(preview_child_label(&sample), "Child 3 of 3");
    }
}
