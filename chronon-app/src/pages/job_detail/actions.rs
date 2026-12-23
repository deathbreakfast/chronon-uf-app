use std::collections::HashMap;

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local_scoped;

use crate::components::{
    build_params_with_bindings, Bindings, ChildFieldsState, ConcurrencyValues,
};
use crate::pages::job_create::components::ShardingValues;
use crate::pages::job_create::form_state::collect_param_values;
use crate::server::{
    run_job_now, update_job, ChildPolicy, JobStatus, OnBusy, ScriptParam, Sharding,
    TemplateFieldError, UpdateJobOutcome, UpdateJobRequest,
};

use super::loaded::JobPageCtx;

#[derive(Clone, Copy)]
pub(super) struct JobDetailFormState {
    pub job_name: RwSignal<String>,
    pub pool: RwSignal<String>,
    pub params: RwSignal<HashMap<String, RwSignal<String>>>,
    pub param_errors: RwSignal<HashMap<String, String>>,
    pub concurrency: ConcurrencyValues,
    /// Parent and set rules, for a job a parent spawns.
    pub child: Option<ChildFieldsState>,
    /// Fixed value or run value per parameter, for a job a parent spawns.
    pub bindings: RwSignal<Bindings>,
    /// Opens the Run values drawer.
    pub drawer_open: RwSignal<bool>,
    /// The parameter the drawer's pick fills.
    pub active_param: RwSignal<Option<String>>,
    pub sharding: ShardingValues,
}

#[derive(Clone, Debug, PartialEq)]
struct UpdateFormValues {
    job_name: String,
    cron_expr: String,
    timezone: Option<String>,
    params: serde_json::Value,
    enabled: bool,
    pool: String,
    expected_revision: u32,
    concurrency: u32,
    on_busy: OnBusy,
    parent_job_id: Option<String>,
    child_policy: Option<ChildPolicy>,
    sharding: Option<Sharding>,
}

fn build_update_payload_from_values(values: UpdateFormValues) -> UpdateJobRequest {
    UpdateJobRequest {
        job_name: values.job_name,
        cron_expr: Some(values.cron_expr).filter(|c| !c.trim().is_empty()),
        timezone: values.timezone.filter(|t| !t.is_empty()),
        params: chronon_backend::normalized_params(values.params),
        enabled: values.enabled,
        pool: Some(values.pool),
        expected_revision: Some(values.expected_revision),
        concurrency: Some(values.concurrency),
        on_busy: Some(values.on_busy),
        parent_job_id: values.parent_job_id.filter(|p| !p.is_empty()),
        child_policy: values.child_policy,
        sharding: values.sharding,
    }
}

/// Opens the Run now dialog. Every job gets the dialog, with or without parameters, so the
/// person sees what will run before it runs.
pub(super) fn open_run_now(open: RwSignal<bool>, loading: RwSignal<bool>) {
    if !loading.get_untracked() {
        open.set(true);
    }
}

/// Run now refused because the job is full and set to skip when busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyRefusal {
    /// The job's Runs at once.
    pub limit: u32,
    /// When the oldest run still going started (RFC 3339), when known.
    pub since: Option<String>,
}

/// Where a failed Run now shows: the busy warning, or an error bar.
#[derive(Clone, Copy)]
pub(super) struct RunNowFailure {
    pub error: RwSignal<Option<crate::errors::FriendlyError>>,
    pub busy: RwSignal<Option<BusyRefusal>>,
}

/// Queues a run with the dialog's values, then hands the new run id to `on_started`.
pub(super) fn submit_run_now(
    job_id: String,
    job_name: String,
    params: serde_json::Value,
    loading: RwSignal<bool>,
    failure: RunNowFailure,
    on_started: Callback<String>,
) {
    spawn_local_scoped(async move {
        match run_job_now(job_id, Some(params)).await {
            Ok(run_id) => {
                loading.set(false);
                on_started.run(run_id);
            }
            Err(e) => {
                match chronon_backend::parse_busy_error(&e.to_string()) {
                    Some((limit, since)) => failure.busy.set(Some(BusyRefusal { limit, since })),
                    None => failure
                        .error
                        .set(Some(crate::errors::friendly_named_error(&e, &job_name, ""))),
                }
                loading.set(false);
            }
        }
    });
}

#[allow(clippy::large_types_passed_by_value)]
pub(super) fn make_edit_callback(
    ctx: JobPageCtx,
    form: JobDetailFormState,
    save_error: RwSignal<Option<crate::errors::FriendlyError>>,
    seed_params: impl Fn() -> HashMap<String, RwSignal<String>> + Send + Sync + 'static,
    seed_bindings: impl Fn() -> Bindings + Send + Sync + 'static,
) -> Callback<()> {
    Callback::new(move |()| {
        if ctx.is_editing.get() {
            return;
        }
        let job = ctx.job.get_untracked();
        save_error.set(None);
        form.job_name.set(job.name.clone());
        form.pool
            .set(crate::server::effective_job_pool(job.pool.as_deref()).to_string());
        form.params.set(seed_params());
        form.bindings.set(seed_bindings());
        if let Some(child) = form.child {
            child.reset_from(&job);
        }
        form.param_errors.set(HashMap::new());
        form.concurrency.reset(job.concurrency.max(1), job.on_busy);
        form.sharding.reset(job.sharding.as_ref());
        ctx.is_editing.set(true);
    })
}

#[allow(clippy::large_types_passed_by_value)]
pub(super) fn make_save_callback(
    ctx: JobPageCtx,
    form: JobDetailFormState,
    script_params: Memo<Vec<ScriptParam>>,
    save_loading: RwSignal<bool>,
    save_error: RwSignal<Option<crate::errors::FriendlyError>>,
) -> Callback<ev::MouseEvent> {
    Callback::new(move |_: ev::MouseEvent| {
        if save_loading.get() {
            return;
        }
        save_error.set(None);
        // Save is off while Runs at once is out of range; the error sits on the field.
        let Ok(concurrency) = form.concurrency.parsed() else {
            return;
        };
        if form.sharding.blocked() {
            return;
        }
        let values = collect_param_values(&form.params.get());
        let bound_on = form.child.is_some();
        let params = match build_params_with_bindings(
            &script_params.get(),
            &values,
            &form.bindings.get(),
            bound_on,
        ) {
            Ok(params) => {
                form.param_errors.set(HashMap::new());
                params
            }
            Err(errors) => {
                form.param_errors.set(errors);
                save_error.set(Some(crate::errors::FriendlyError::new(
                    "Fix the marked parameters",
                    "Each one says what it needs. Then save again.",
                )));
                return;
            }
        };
        let job = ctx.job.get_untracked();
        let payload = build_update_payload_from_values(UpdateFormValues {
            job_name: form.job_name.get(),
            cron_expr: job.cron.clone(),
            timezone: job.timezone.clone(),
            params,
            enabled: job.status == JobStatus::Active,
            pool: form.pool.get(),
            expected_revision: job.revision,
            concurrency,
            on_busy: form.concurrency.on_busy_value(),
            parent_job_id: form.child.map(|c| c.parent.get()),
            child_policy: form.child.map(|c| c.policy()),
            sharding: form.sharding.value(),
        });
        save_loading.set(true);
        spawn_local_scoped(async move {
            match update_job(job.id.clone(), payload).await {
                Ok(UpdateJobOutcome::Saved { revision, .. }) => {
                    ctx.flash
                        .set(Some(format!("Configuration saved as revision {revision}.")));
                    ctx.refresh.run(());
                    ctx.is_editing.set(false);
                }
                Ok(conflict @ UpdateJobOutcome::Conflict { .. }) => {
                    save_error.set(crate::errors::stale_revision(&conflict));
                }
                Err(e) => {
                    let text = e.to_string();
                    // A run value Chronon refuses goes back on its parameter's field.
                    if let Some((param, message)) = TemplateFieldError::parse_server_text(&text) {
                        form.param_errors.update(|errors| {
                            errors.insert(param, message);
                        });
                        save_error.set(Some(crate::errors::FriendlyError::new(
                            "Fix the marked parameters",
                            "Each one says what it needs. Then save again.",
                        )));
                    } else if let Some(message) = chronon_backend::parse_cursor_error(&text) {
                        form.sharding.save_error.set(Some(message));
                    } else {
                        save_error.set(Some(crate::errors::friendly_job_error(&e, &job)));
                    }
                }
            }
            save_loading.set(false);
        });
    })
}

pub(super) fn make_cancel_callback(
    ctx: JobPageCtx,
    save_error: RwSignal<Option<crate::errors::FriendlyError>>,
) -> Callback<ev::MouseEvent> {
    Callback::new(move |_: ev::MouseEvent| {
        save_error.set(None);
        ctx.is_editing.set(false);
    })
}

#[cfg(test)]
mod tests {
    use super::{build_update_payload_from_values, UpdateFormValues};

    #[test]
    fn build_update_payload_normalizes_empty_timezone_and_cron() {
        let payload = build_update_payload_from_values(UpdateFormValues {
            job_name: "job-a".to_string(),
            cron_expr: String::new(),
            timezone: Some(String::new()),
            params: serde_json::Value::Null,
            enabled: true,
            pool: "chronon-mve-a".to_string(),
            expected_revision: 3,
            concurrency: 5,
            on_busy: crate::server::OnBusy::Queue,
            parent_job_id: Some(String::new()),
            child_policy: None,
            sharding: None,
        });

        assert_eq!(payload.job_name, "job-a");
        assert_eq!(payload.cron_expr, None);
        assert_eq!(payload.timezone, None);
        assert_eq!(payload.params, serde_json::json!({}));
        assert!(payload.enabled);
        assert_eq!(payload.pool.as_deref(), Some("chronon-mve-a"));
        assert_eq!(payload.expected_revision, Some(3));
        assert_eq!(payload.concurrency, Some(5));
        assert_eq!(payload.on_busy, Some(crate::server::OnBusy::Queue));
    }
}
