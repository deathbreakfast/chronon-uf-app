//! The fields of a job a parent spawns: its parent job, the set's rules, what runs after the
//! set, and who each child runs as. Shared by the create form and the job's edit form.

use leptos::prelude::*;
use orbital::components::{FormHint, SpacingSize};
use orbital::primitives::{
    Field, Flex, Input, MessageBar, MessageBarBody, MessageBarIntent, Select,
};

use crate::server::{
    parent_job_options, ChildActor, ChildPolicy, Job, OnChildFailure, OnParentRetry,
    ParentJobOption, ParentRunSample, ParentWaits,
};

/// Default item field an actor is read from with "An actor in each child's item".
const ITEM_ACTOR_FIELD: &str = "actor";

/// The child fields' values, plus the jobs they can name (loaded on the client).
#[derive(Clone, Copy)]
pub struct ChildFieldsState {
    /// Parent job id.
    pub parent: RwSignal<String>,
    /// `for_all` or `never`.
    pub parent_waits: RwSignal<String>,
    /// `continue`, `stop_siblings` or `fail_parent`.
    pub on_failure: RwSignal<String>,
    /// `skip_finished` or `rerun_all`.
    pub on_retry: RwSignal<String>,
    /// Job id to run after the set; empty for nothing.
    pub then: RwSignal<String>,
    /// `inherit`, `from_item` or `service_user`.
    pub actor: RwSignal<String>,
    /// The item field (`from_item`) or service user (`service_user`).
    pub actor_detail: RwSignal<String>,
    /// The jobs a child job can name, once loaded.
    pub options: RwSignal<Option<Result<Vec<ParentJobOption>, String>>>,
}

const fn waits_key(w: ParentWaits) -> &'static str {
    match w {
        ParentWaits::ForAll => "for_all",
        ParentWaits::Never => "never",
    }
}

const fn failure_key(f: OnChildFailure) -> &'static str {
    match f {
        OnChildFailure::Continue => "continue",
        OnChildFailure::StopSiblings => "stop_siblings",
        OnChildFailure::FailParent => "fail_parent",
    }
}

const fn retry_key(r: OnParentRetry) -> &'static str {
    match r {
        OnParentRetry::SkipFinished => "skip_finished",
        OnParentRetry::RerunAll => "rerun_all",
    }
}

impl ChildFieldsState {
    /// Default rules, loading the jobs a child job can name except `exclude`.
    #[must_use]
    pub fn new(exclude: Option<String>) -> Self {
        let options = crate::utils::client_fetch(move || {
            let exclude = exclude.clone();
            async move { Some(parent_job_options(exclude).await.map_err(|e| e.to_string())) }
        });
        let state = Self {
            parent: RwSignal::new(String::new()),
            parent_waits: RwSignal::new(String::new()),
            on_failure: RwSignal::new(String::new()),
            on_retry: RwSignal::new(String::new()),
            then: RwSignal::new(String::new()),
            actor: RwSignal::new(String::new()),
            actor_detail: RwSignal::new(String::new()),
            options,
        };
        state.reset(None, &ChildPolicy::default());
        state
    }

    /// Set every field from a stored parent and policy.
    pub fn reset(&self, parent: Option<&str>, policy: &ChildPolicy) {
        self.parent.set(parent.unwrap_or_default().to_string());
        self.parent_waits
            .set(waits_key(policy.parent_waits).to_string());
        self.on_failure
            .set(failure_key(policy.on_child_failure).to_string());
        self.on_retry
            .set(retry_key(policy.on_parent_retry).to_string());
        self.then.set(policy.then.clone().unwrap_or_default());
        let (actor, detail) = match &policy.actor {
            ChildActor::Inherit => ("inherit", String::new()),
            ChildActor::FromItem(field) => ("from_item", field.clone()),
            ChildActor::ServiceUser(id) => ("service_user", id.clone()),
        };
        self.actor.set(actor.to_string());
        self.actor_detail.set(detail);
    }

    /// Set every field from a job a parent spawns.
    pub fn reset_from(&self, job: &Job) {
        self.reset(
            job.parent_job_id.as_deref(),
            &job.child_policy.clone().unwrap_or_default(),
        );
    }

    /// The rules as Chronon stores them.
    #[must_use]
    pub fn policy(&self) -> ChildPolicy {
        let detail = self.actor_detail.get_untracked().trim().to_string();
        ChildPolicy {
            parent_waits: if self.parent_waits.get_untracked() == "never" {
                ParentWaits::Never
            } else {
                ParentWaits::ForAll
            },
            on_child_failure: match self.on_failure.get_untracked().as_str() {
                "stop_siblings" => OnChildFailure::StopSiblings,
                "fail_parent" => OnChildFailure::FailParent,
                _ => OnChildFailure::Continue,
            },
            on_parent_retry: if self.on_retry.get_untracked() == "rerun_all" {
                OnParentRetry::RerunAll
            } else {
                OnParentRetry::SkipFinished
            },
            then: Some(self.then.get_untracked()).filter(|t| !t.is_empty()),
            actor: match self.actor.get_untracked().as_str() {
                "from_item" => ChildActor::FromItem(if detail.is_empty() {
                    ITEM_ACTOR_FIELD.to_string()
                } else {
                    detail
                }),
                "service_user" => ChildActor::ServiceUser(detail),
                _ => ChildActor::Inherit,
            },
        }
    }

    /// The chosen parent's last run, for the parameter hints.
    #[must_use]
    pub fn sample(&self) -> Option<ParentRunSample> {
        let parent = self.parent.get();
        self.options.with(|o| {
            o.as_ref()
                .and_then(|r| r.as_ref().ok())
                .and_then(|jobs| jobs.iter().find(|j| j.job_id == parent))
                .and_then(|j| j.last_run.clone())
        })
    }

    /// True once loaded with no job to name as parent.
    #[must_use]
    pub fn no_parents(&self) -> bool {
        self.options
            .with(|o| matches!(o, Some(Ok(jobs)) if jobs.is_empty()))
    }
}

/// Parent job, the set's rules, Then run, and who each child runs as.
#[component]
#[allow(clippy::too_many_lines)]
pub fn ChildFields(
    /// The fields' values.
    state: ChildFieldsState,
    /// Error on the parent field from the last save.
    #[prop(optional, into)]
    parent_error: Signal<Option<String>>,
) -> impl IntoView {
    // Start on the first job once the list loads.
    Effect::new(move |_| {
        if let Some(Ok(jobs)) = state.options.get() {
            if state.parent.get_untracked().is_empty() {
                if let Some(first) = jobs.first() {
                    state.parent.set(first.job_id.clone());
                }
            }
        }
    });

    let parent_hint = move || {
        let parent = state.parent.get();
        state.options.with(|o| {
            o.as_ref()
                .and_then(|r| r.as_ref().ok())
                .and_then(|jobs| jobs.iter().find(|j| j.job_id == parent))
                .map(|j| {
                    let mut text = format!(
                        "{}. Its script decides how many children to spawn.",
                        j.schedule_text
                    );
                    if let Some(line) = &j.spawned_line {
                        text.push(' ');
                        text.push_str(line);
                    }
                    text
                })
                .unwrap_or_default()
        })
    };

    move || {
        match state.options.get() {
        None => ().into_any(),
        Some(Err(e)) => view! {
            <MessageBar intent=MessageBarIntent::Error>
                <MessageBarBody>{format!("Couldn't load the jobs to choose a parent from. {e}")}</MessageBarBody>
            </MessageBar>
        }
        .into_any(),
        Some(Ok(jobs)) if jobs.is_empty() => view! {
            <div data-testid="no-parent-warning">
                <MessageBar intent=MessageBarIntent::Warning>
                    <MessageBarBody>
                        "A parent is a job whose script spawns children, and you need Edit on it. Create the parent job first, or ask its owner for Edit, then come back."
                    </MessageBarBody>
                </MessageBar>
            </div>
        }
        .into_any(),
        Some(Ok(jobs)) => {
            let parents = jobs.clone();
            let then_jobs: Vec<ParentJobOption> =
                jobs.into_iter().filter(|j| j.on_demand).collect();
            view! {
                <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                    <div data-testid="child-parent">
                        <Field label="Parent job" required=true>
                            <Select bind=state.parent>
                                {parents.into_iter().map(|j| view! {
                                    <option value=j.job_id>{j.job_name}</option>
                                }).collect_view()}
                            </Select>
                            <crate::components::FieldErrorSlot error=parent_error />
                        </Field>
                        <FormHint>{parent_hint}</FormHint>
                    </div>
                    <div data-testid="child-parent-waits">
                        <Field label="The parent">
                            <Select bind=state.parent_waits>
                                <option value="for_all">"Waits for every child"</option>
                                <option value="never">"Finishes without waiting"</option>
                            </Select>
                        </Field>
                    </div>
                    <div data-testid="child-on-failure">
                        <Field label="If a child fails after its retries">
                            <Select bind=state.on_failure>
                                <option value="continue">"Carry on with the rest"</option>
                                <option value="stop_siblings">"Stop the rest and fail the parent"</option>
                                <option value="fail_parent">"Finish the rest, then fail the parent"</option>
                            </Select>
                        </Field>
                    </div>
                    <div data-testid="child-on-retry">
                        <Field label="If the parent is retried">
                            <Select bind=state.on_retry>
                                <option value="skip_finished">"Skip children that finished"</option>
                                <option value="rerun_all">"Run every child again"</option>
                            </Select>
                        </Field>
                    </div>
                    <div data-testid="child-then">
                        <Field label="Then run">
                            <Select bind=state.then>
                                <option value="">"Nothing"</option>
                                {then_jobs.into_iter().map(|j| view! {
                                    <option value=j.job_id>{j.job_name}</option>
                                }).collect_view()}
                            </Select>
                        </Field>
                        <FormHint>"Runs once every child has finished. Only Run now and child jobs can follow a set."</FormHint>
                    </div>
                    <div data-testid="child-actor">
                        <Field label="Each child runs as">
                            <Select bind=state.actor>
                                <option value="inherit">"The parent's actor"</option>
                                <option value="from_item">"An actor in each child's item"</option>
                                <option value="service_user">"A service user"</option>
                            </Select>
                        </Field>
                        <Show when=move || state.actor.get() == "service_user">
                            <Field label="Service user">
                                <Input bind=state.actor_detail />
                            </Field>
                        </Show>
                        <FormHint>"Children can't run as anyone the parent can't act for."</FormHint>
                    </div>
                </Flex>
            }
            .into_any()
        }
    }
    }
}
