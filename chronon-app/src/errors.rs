//! Plain-language errors for every Chronon message bar.
//!
//! Server functions fail with `ServerFnError` strings written for logs
//! (`error running server function: permission_denied::chronon_job.…`). [`friendly_error`]
//! turns each class into a title that says what happened and a detail that says what to do,
//! so no raw server text reaches the screen. [`ErrorBar`] shows the pair.

use leptos::prelude::*;
use orbital::primitives::{MessageBar, MessageBarBody, MessageBarIntent, MessageBarTitle};

use crate::permissions::denied_resource;
use crate::server::{Job, UpdateJobOutcome};

/// What went wrong and what to do about it, ready for a message bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendlyError {
    /// Short sentence naming what happened, such as "You can't run this job".
    pub title: String,
    /// What it means and what to do next.
    pub detail: String,
}

impl FriendlyError {
    /// A title and a detail.
    pub fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
        }
    }
}

/// Why a failure happened, as far as the message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    /// The reader lacks `action` on a job.
    PermissionDenied {
        /// Gauge action: View, Run, Edit, Maintain or Delete.
        action: String,
    },
    /// Creating jobs needs Chronon admin.
    CreateDenied,
    /// A job already has this name.
    NameTaken {
        /// The name that's taken.
        name: String,
    },
    /// The coordinator didn't answer or failed a read or write.
    Unavailable,
    /// The host hasn't wired Chronon's backend or script registry.
    BackendMissing,
    /// Writes need a verified email.
    EmailUnverified,
    /// The session ended.
    SignedOut,
    /// The job is gone.
    JobMissing,
    /// A field the person filled in is wrong; the message is already a plain sentence.
    Input(String),
    /// Run now on a platform job.
    SystemJob,
    /// Run now on a full job set to skip when busy.
    Busy {
        /// The job's Runs at once.
        limit: u32,
    },
    /// Anything else.
    Other,
}

const SERVER_FN_PREFIX: &str = "error running server function:";

/// Backend validation messages that are already written for people (see
/// `chronon_backend::ChrononIdError`, `ChrononScheduleError` and `UnknownPoolError`).
const INPUT_PREFIXES: &[&str] = &[
    "Job name ",
    "Script selection ",
    "Script name ",
    "Cron expression ",
    "Invalid cron expression",
    "Run-once datetime ",
    "Pool '",
];

/// Sorts a raw server error message into an [`ErrorClass`].
#[must_use]
pub fn classify(raw: &str) -> ErrorClass {
    let message = raw
        .find(SERVER_FN_PREFIX)
        .map_or(raw, |at| &raw[at + SERVER_FN_PREFIX.len()..])
        .trim();
    if let Some((_, action)) = denied_resource(message) {
        return ErrorClass::PermissionDenied { action };
    }
    if message.contains("permission_denied::") {
        return ErrorClass::CreateDenied;
    }
    if let Some(name) = message
        .strip_prefix("A job named '")
        .and_then(|rest| rest.strip_suffix("' already exists"))
    {
        return ErrorClass::NameTaken {
            name: name.to_string(),
        };
    }
    if message.contains("not in request context") {
        return ErrorClass::BackendMissing;
    }
    if message.starts_with("Email verification is required") {
        return ErrorClass::EmailUnverified;
    }
    if message.starts_with("Authentication is required") {
        return ErrorClass::SignedOut;
    }
    if let Some((limit, _)) = chronon_backend::parse_busy_error(message) {
        return ErrorClass::Busy { limit };
    }
    if message.starts_with("Platform System jobs") {
        return ErrorClass::SystemJob;
    }
    if message.starts_with("Job ") && message.ends_with(" not found") {
        return ErrorClass::JobMissing;
    }
    if let Some(input) = INPUT_PREFIXES
        .iter()
        .find(|p| message.starts_with(*p))
        .map(|_| message)
    {
        return ErrorClass::Input(sentence(input));
    }
    let unavailable = [
        "Failed to ",
        "error reaching server",
        "Chronon IO",
        "connection",
        "timed out",
    ];
    if unavailable.iter().any(|m| message.contains(m)) {
        return ErrorClass::Unavailable;
    }
    ErrorClass::Other
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with('.') {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

/// The verb for "You can't … this job" and the role that grants `action`.
fn action_words(action: &str) -> (&'static str, &'static str) {
    match action {
        "Run" => ("run", "Can run"),
        "Edit" => ("change", "Can edit"),
        "View" => ("see", "Can view"),
        "Delete" => ("delete", "Owner"),
        _ => ("change who can use", "Owner"),
    }
}

/// Joins names as "A", "A and B" or "A, B and C".
fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn friendly(class: &ErrorClass, job: Option<(&str, &str)>) -> FriendlyError {
    match class {
        ErrorClass::PermissionDenied { action } => {
            let (verb, role) = action_words(action);
            let detail = match job {
                Some((name, owners)) if !owners.is_empty() => {
                    let owners: Vec<&str> = owners.split(", ").collect();
                    format!(
                        "That needs {role} on {name}. Owners: {}.",
                        and_list(&owners)
                    )
                }
                Some((name, _)) => {
                    format!("That needs {role} on {name}. Ask one of its owners for access.")
                }
                None => format!("That needs {role} on the job. Ask one of its owners for access."),
            };
            FriendlyError::new(format!("You can't {verb} this job"), detail)
        }
        ErrorClass::CreateDenied => FriendlyError::new(
            "You can't create jobs",
            "That needs Chronon admin. Ask a Chronon admin to add you.",
        ),
        ErrorClass::NameTaken { name } => FriendlyError::new(
            format!("There's already a job called {name}"),
            "Pick another name, or open that job to change it.",
        ),
        ErrorClass::Unavailable => FriendlyError::new(
            "Chronon isn't answering",
            "The scheduler on this site didn't respond. Scheduled runs may be late. Try again in a minute.",
        ),
        ErrorClass::BackendMissing => FriendlyError::new(
            "Chronon isn't set up on this site",
            "The site hasn't connected Chronon's scheduler yet. Ask whoever runs the site to finish setting it up.",
        ),
        ErrorClass::EmailUnverified => FriendlyError::new(
            "Verify your email first",
            "Chronon needs a verified email before you change or run a job. Check your inbox for the link.",
        ),
        ErrorClass::SignedOut => {
            FriendlyError::new("You're signed out", "Sign in again, then try once more.")
        }
        ErrorClass::JobMissing => FriendlyError::new(
            "That job isn't there anymore",
            "Someone may have deleted or renamed it. Go back to Jobs to find it.",
        ),
        ErrorClass::Input(text) => FriendlyError::new("Check what you entered", text.clone()),
        ErrorClass::SystemJob => FriendlyError::new(
            "This job only runs on its schedule",
            "It belongs to the platform, so Run now is off for it.",
        ),
        ErrorClass::Busy { limit } => FriendlyError::new(
            "Nothing started: the job is full",
            format!(
                "It runs {limit} at once and is set to skip when busy. Edit the job to queue instead."
            ),
        ),
        ErrorClass::Other => FriendlyError::new(
            "Chronon couldn't finish that",
            "Try again. If it keeps happening, tell whoever runs the site.",
        ),
    }
}

/// The title and detail for a failed server call.
#[must_use]
pub fn friendly_error(err: &ServerFnError) -> FriendlyError {
    friendly(&classify(&err.to_string()), None)
}

/// [`friendly_error`] for a message already stripped of its server-function prefix.
#[must_use]
pub fn friendly_message(raw: &str) -> FriendlyError {
    friendly(&classify(raw), None)
}

/// Like [`friendly_error`], naming the job and its owners in a permission error.
#[must_use]
pub fn friendly_job_error(err: &ServerFnError, job: &Job) -> FriendlyError {
    friendly_named_error(err, &job.name, &job.owner_team)
}

/// Like [`friendly_job_error`] from the job's name and owners (`", "`-separated, or empty).
#[must_use]
pub fn friendly_named_error(err: &ServerFnError, job_name: &str, owners: &str) -> FriendlyError {
    friendly(&classify(&err.to_string()), Some((job_name, owners)))
}

/// The title and detail for a save that lost to a newer revision.
#[must_use]
pub fn stale_revision(outcome: &UpdateJobOutcome) -> Option<FriendlyError> {
    match outcome {
        UpdateJobOutcome::Conflict { revision, by, at } => Some(FriendlyError::new(
            "Someone saved this job while you were editing",
            format!(
                "{by} saved revision {revision} on {}. Reload to see it, then make your change again.",
                crate::components::format_run_time(at)
            ),
        )),
        UpdateJobOutcome::Saved { .. } => None,
    }
}

/// An error message bar with a title and what to do.
#[component]
pub fn ErrorBar(
    /// What to show.
    #[prop(into)]
    error: FriendlyError,
    /// Test id on the bar.
    #[prop(optional, into)]
    testid: Option<&'static str>,
) -> impl IntoView {
    view! {
        <div data-testid=testid.unwrap_or("chronon-error-bar")>
            <MessageBar intent=MessageBarIntent::Error>
                <MessageBarBody>
                    <MessageBarTitle>{error.title}</MessageBarTitle>
                    {error.detail}
                </MessageBarBody>
            </MessageBar>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(message: &str) -> ServerFnError {
        ServerFnError::new(message)
    }

    fn job(name: &str, owners: &str) -> Job {
        serde_json::from_value(serde_json::json!({
            "id": "j1", "name": name, "script_name": "s", "cron": "", "status": "active",
            "revision": 1, "params": {}, "owner_team": owners,
        }))
        .expect("job")
    }

    #[test]
    fn busy_refusal_is_its_own_class() {
        let raw = format!(
            "error running server function: {}",
            chronon_backend::busy_error_text(2, None)
        );
        assert_eq!(classify(&raw), ErrorClass::Busy { limit: 2 });
        let e = friendly_error(&err(&chronon_backend::busy_error_text(2, None)));
        assert_eq!(e.title, "Nothing started: the job is full");
    }

    #[test]
    fn permission_denied_names_the_role_job_and_owners() {
        let e = friendly_job_error(
            &err("permission_denied::chronon_job.j1.Run"),
            &job("nightly-thumbnails", "Media, Chronon admins"),
        );
        assert_eq!(e.title, "You can't run this job");
        assert_eq!(
            e.detail,
            "That needs Can run on nightly-thumbnails. Owners: Media and Chronon admins."
        );
    }

    #[test]
    fn permission_denied_without_owners_says_who_to_ask() {
        let e = friendly_job_error(
            &err("permission_denied::chronon_job.j1.Edit"),
            &job("weekly", ""),
        );
        assert_eq!(e.title, "You can't change this job");
        assert!(e.detail.starts_with("That needs Can edit on weekly."));
    }

    #[test]
    fn name_taken_names_the_job() {
        let e = friendly_error(&err("A job named 'nightly-thumbnails' already exists"));
        assert_eq!(e.title, "There's already a job called nightly-thumbnails");
        assert_eq!(
            e.detail,
            "Pick another name, or open that job to change it."
        );
    }

    #[test]
    fn coordinator_failures_read_as_not_answering() {
        for raw in [
            "Failed to list runs: io error",
            "Failed to run job: store closed",
            "error reaching server to call server function: TypeError",
        ] {
            assert_eq!(friendly_error(&err(raw)).title, "Chronon isn't answering");
        }
    }

    #[test]
    fn backend_missing_and_unverified_and_signed_out() {
        assert_eq!(
            classify("Chronon backend not in request context"),
            ErrorClass::BackendMissing
        );
        assert_eq!(
            classify("Email verification is required for this action"),
            ErrorClass::EmailUnverified
        );
        assert_eq!(
            classify("Authentication is required for this action"),
            ErrorClass::SignedOut
        );
        assert_eq!(
            classify("permission_denied::ChrononAdmin"),
            ErrorClass::CreateDenied
        );
    }

    #[test]
    fn input_errors_keep_their_sentence() {
        let e = friendly_error(&err("Invalid cron expression: bad field"));
        assert_eq!(e.title, "Check what you entered");
        assert_eq!(e.detail, "Invalid cron expression: bad field.");
    }

    #[test]
    fn no_raw_server_text_reaches_the_screen_sad() {
        for raw in [
            "error running server function: something exploded at line 4",
            "Job abc not found",
            "Platform System jobs cannot be triggered via run_now; they run on schedule only",
        ] {
            let e = friendly_error(&err(raw));
            let shown = format!("{} {}", e.title, e.detail);
            assert!(!shown.contains("server function"), "{shown}");
            assert!(!shown.contains("run_now"), "{shown}");
            assert!(!shown.contains("abc"), "{shown}");
        }
    }

    #[test]
    fn stale_revision_says_who_and_when() {
        let e = stale_revision(&UpdateJobOutcome::Conflict {
            revision: 4,
            by: "Kenji Watanabe".into(),
            at: "2026-11-25T10:12:00+00:00".into(),
        })
        .expect("conflict");
        assert_eq!(e.title, "Someone saved this job while you were editing");
        assert!(e
            .detail
            .starts_with("Kenji Watanabe saved revision 4 on Wed, Nov 25 at 10:12 UTC."));
    }
}
