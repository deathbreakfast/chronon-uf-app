pub mod components;
pub mod form_state;

use std::collections::HashMap;

use leptos::ev;
use leptos::prelude::*;
use leptos_router::hooks::{use_navigate, use_query_map};
use leptos_router::NavigateOptions;
use orbital::components::{ContentContainer, SpacingSize, Title3};
use orbital::primitives::{
    Breadcrumb, BreadcrumbButton, BreadcrumbDivider, BreadcrumbItem, Flex, MessageBar,
    MessageBarBody, MessageBarIntent, MessageBarTitle,
};

use crate::components::{
    build_params_with_bindings, seed_bindings, Bindings, ChildFieldsState, ConcurrencyFields,
    ConcurrencyValues, RunValuesDrawer,
};
use crate::server::{
    create_job, get_scripts, CreateJobRequest, CreateJobScheduleType, OnBusy, ScheduleField,
    SchedulePreview, Script, TemplateFieldError, DEFAULT_POOL,
};
use components::{
    ActionsSection, AdvancedOptionsSection, BasicInfoSection, OwnedBySection, ParametersSection,
    RunOnceFields, ScheduleSection, ShardingCard, ShardingValues,
};
use form_state::{
    collect_param_values, errors_summary, run_once_instant, seed_param_signals, FieldErrors,
};

/// Label for a field-error key in the summary at the top of the form.
fn field_label(key: &str) -> String {
    match key {
        "job_name" => "Job name".to_string(),
        "script" => "Script".to_string(),
        "cron" => "Cron".to_string(),
        "timezone" => "Timezone".to_string(),
        "run_once" => "Date and time".to_string(),
        "parent" => "Parent job".to_string(),
        other => other.strip_prefix("param:").unwrap_or(other).to_string(),
    }
}

/// Schedule type for job creation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScheduleType {
    /// Recurring schedule driven by a cron expression.
    #[default]
    Cron,
    /// One-shot execution at a specific time.
    RunOnce,
    /// No automatic schedule; the job only runs when triggered manually.
    Manual,
    /// Runs only when a run of its parent job spawns it.
    Child,
}

/// Binds the parameter in focus to `name`; with none in focus, the first parameter on From
/// the run that has no value yet, else the first parameter.
pub fn pick_run_value(bindings: RwSignal<Bindings>, active: RwSignal<Option<String>>, name: &str) {
    let all = bindings.get_untracked();
    let target = active
        .get_untracked()
        .and_then(|p| all.get(&p).copied())
        .or_else(|| {
            let mut open: Vec<(&String, &crate::components::ParamBinding)> = all
                .iter()
                .filter(|(_, b)| b.is_from_run() && b.name.get_untracked().trim().is_empty())
                .collect();
            open.sort_by(|a, b| a.0.cmp(b.0));
            open.first().map(|(_, b)| **b)
        })
        .or_else(|| {
            let mut names: Vec<&String> = all.keys().collect();
            names.sort();
            names.first().and_then(|n| all.get(*n).copied())
        });
    if let Some(binding) = target {
        binding.bind_to(name);
    }
}

/// Job creation page
#[allow(clippy::too_many_lines)]
#[component]
pub fn ChrononJobCreatePage() -> impl IntoView {
    let navigate = use_navigate();
    let navigate_store = StoredValue::new(navigate);
    let scripts_res = Resource::new(|| (), |()| async move { get_scripts().await });

    // Form state
    let job_name = RwSignal::new(String::new());
    // `?script=` (from the Scripts page's Schedule it) picks the script up front.
    let selected_script = RwSignal::new(
        use_query_map()
            .get_untracked()
            .get("script")
            .unwrap_or_default(),
    );
    let schedule_type = RwSignal::new(ScheduleType::Cron);
    let cron_expression = RwSignal::new(String::from("0 3 * * *"));
    let timezone = RwSignal::new(String::from("UTC"));
    let preview = RwSignal::new(SchedulePreview::default());
    let run_once = RunOnceFields {
        date: RwSignal::new(String::new()),
        time: RwSignal::new(String::from("02:00")),
        timezone: RwSignal::new(String::from("UTC")),
    };
    let param_signals = RwSignal::new(HashMap::<String, RwSignal<String>>::new());
    let param_errors = RwSignal::new(HashMap::<String, String>::new());
    let errors = RwSignal::new(FieldErrors::new());

    // Advanced options (use String for input binding)
    let show_advanced = RwSignal::new(false);
    let concurrency = ConcurrencyValues::new(1, OnBusy::Skip);
    let sharding = ShardingValues::new();
    let timeout_seconds = RwSignal::new(String::from("300"));
    let owned_by = RwSignal::new(String::new());
    let max_retries = RwSignal::new(String::from("3"));
    let pool = RwSignal::new(String::from(DEFAULT_POOL));
    let create_loading = RwSignal::new(false);
    let create_error = RwSignal::new(None::<crate::errors::FriendlyError>);
    let child = ChildFieldsState::new(None);
    let bindings = RwSignal::new(Bindings::new());
    let drawer_open = RwSignal::new(false);
    let active_param = RwSignal::new(None::<String>);
    let is_child = Signal::derive(move || schedule_type.get() == ScheduleType::Child);
    let sample = Signal::derive(move || child.sample());

    // Seed param defaults when the selected script changes.
    Effect::new(move || {
        let script_name = selected_script.get();
        let scripts = scripts_res.get().and_then(Result::ok).unwrap_or_default();
        if script_name.is_empty() {
            param_signals.set(HashMap::new());
            bindings.set(Bindings::new());
            return;
        }
        if let Some(script) = scripts.iter().find(|s| s.name == script_name) {
            param_signals.set(seed_param_signals(&script.params));
            bindings.set(seed_bindings(&script.params, None));
        }
    });

    let scripts = Memo::new(move |_| scripts_res.get().and_then(Result::ok).unwrap_or_default());

    // Action callbacks
    let on_cancel = Callback::new(move |_: ev::MouseEvent| {
        navigate_store.with_value(|navigate| {
            navigate(crate::paths::JOBS, NavigateOptions::default());
        });
    });
    let on_create = Callback::new(move |_: ev::MouseEvent| {
        if create_loading.get() {
            return;
        }
        create_error.set(None);

        // Check every field at once so each error sits on its field.
        let mut found = FieldErrors::new();
        if let Err(e) = chronon_backend::validate_job_name(&job_name.get()) {
            let message = if job_name.get().trim().is_empty() {
                "Enter a job name.".to_string()
            } else {
                e.to_string()
            };
            found.push(("job_name".into(), message));
        }
        let scripts: Vec<Script> = scripts_res.get().and_then(Result::ok).unwrap_or_default();
        let script = scripts
            .iter()
            .find(|s| s.name == selected_script.get())
            .cloned();
        if script.is_none() {
            found.push(("script".into(), "Choose a script.".into()));
        }
        let mut run_once_at = None;
        match schedule_type.get() {
            ScheduleType::Cron => {
                if let Err(e) =
                    chronon_backend::validate_cron(&cron_expression.get(), &timezone.get())
                {
                    let key = if e.field == ScheduleField::Timezone {
                        "timezone"
                    } else {
                        "cron"
                    };
                    found.push((key.into(), e.message));
                }
            }
            ScheduleType::RunOnce => {
                match run_once_instant(
                    &run_once.date.get(),
                    &run_once.time.get(),
                    &run_once.timezone.get(),
                ) {
                    None => found.push(("run_once".into(), "Pick a date and a time.".into())),
                    Some(at) if at <= chrono::Utc::now() => {
                        found.push(("run_once".into(), "Pick a time in the future.".into()));
                    }
                    Some(at) => run_once_at = Some(at.to_rfc3339()),
                }
            }
            ScheduleType::Manual => {}
            ScheduleType::Child => {
                if child.parent.get().is_empty() {
                    found.push(("parent".into(), "Choose the parent job.".into()));
                }
            }
        }
        let values = collect_param_values(&param_signals.get());
        let bound_on = is_child.get();
        let params = match script
            .as_ref()
            .map(|s| build_params_with_bindings(&s.params, &values, &bindings.get(), bound_on))
        {
            Some(Ok(params)) => {
                param_errors.set(HashMap::new());
                params
            }
            Some(Err(by_field)) => {
                // Keep the script's parameter order in the summary.
                for p in script
                    .as_ref()
                    .map(|s| s.params.clone())
                    .unwrap_or_default()
                {
                    if let Some(message) = by_field.get(&p.name) {
                        found.push((format!("param:{}", p.name), message.clone()));
                    }
                }
                param_errors.set(by_field);
                serde_json::json!({})
            }
            None => serde_json::json!({}),
        };
        errors.set(found.clone());
        let Ok(runs_at_once) = concurrency.parsed() else {
            // The error already sits on the field, and Create is off until it's fixed.
            return;
        };
        if sharding.blocked() {
            // Same: each shard error sits on its field.
            return;
        }
        if !found.is_empty() {
            return;
        }

        create_loading.set(true);
        let is_cron = matches!(schedule_type.get(), ScheduleType::Cron);
        let payload = CreateJobRequest {
            job_name: job_name.get().trim().to_string(),
            script_name: selected_script.get(),
            schedule_type: match schedule_type.get() {
                ScheduleType::Cron => CreateJobScheduleType::Cron,
                ScheduleType::RunOnce => CreateJobScheduleType::RunOnce,
                ScheduleType::Manual => CreateJobScheduleType::Manual,
                ScheduleType::Child => CreateJobScheduleType::Child,
            },
            cron_expr: is_cron.then(|| cron_expression.get()),
            timezone: is_cron
                .then(|| timezone.get())
                .filter(|tz| !tz.trim().is_empty()),
            run_once_at,
            params,
            concurrency: runs_at_once,
            on_busy: concurrency.on_busy_value(),
            timeout_seconds: timeout_seconds.get().parse::<u32>().unwrap_or(300),
            max_retries: max_retries.get().parse::<u32>().unwrap_or(3),
            pool: Some(pool.get()),
            owned_by: Some(owned_by.get()).filter(|g| !g.is_empty()),
            parent_job_id: bound_on.then(|| child.parent.get()),
            child_policy: bound_on.then(|| child.policy()),
            sharding: sharding.value(),
        };

        leptos::task::spawn_local_scoped(async move {
            match create_job(payload).await {
                Ok(id) => navigate_store.with_value(|navigate| {
                    navigate(
                        &format!("{}?created=1", chronon_backend::chronon_job_path(&id)),
                        NavigateOptions::default(),
                    );
                }),
                Err(err) => {
                    let text = err.to_string();
                    // A run value Chronon refuses goes back on its parameter's field.
                    if let Some((param, message)) = TemplateFieldError::parse_server_text(&text) {
                        param_errors.update(|e| {
                            e.insert(param.clone(), message.clone());
                        });
                        errors.set(vec![(format!("param:{param}"), message)]);
                    } else if let Some(message) = chronon_backend::parse_cursor_error(&text) {
                        // A cursor field Chronon refused goes on the Cursor field.
                        sharding.save_error.set(Some(message));
                    } else {
                        create_error.set(Some(crate::errors::friendly_error(&err)));
                    }
                }
            }
            create_loading.set(false);
        });
    });

    let errors_signal = Signal::derive(move || errors.get());

    view! {
        <ContentContainer max_width="900px" data_testid="chronon-job-create-page">
            <div id="chronon-job-create-page">
            <Flex vertical=true gap=SpacingSize::Size240.flex_gap()>
                <div id="chronon-job-create-back" data-testid="job-create-breadcrumb">
                    <Breadcrumb>
                        <BreadcrumbItem>
                            <a href=crate::paths::JOBS>
                                <BreadcrumbButton>"Jobs"</BreadcrumbButton>
                            </a>
                        </BreadcrumbItem>
                        <BreadcrumbDivider />
                        <BreadcrumbItem>
                            <BreadcrumbButton current=true>"New job"</BreadcrumbButton>
                        </BreadcrumbItem>
                    </Breadcrumb>
                </div>

                <Title3>"New job"</Title3>

                <Show when=move || !errors.get().is_empty()>
                    <div data-testid="create-errors-summary">
                        <MessageBar intent=MessageBarIntent::Error>
                            <MessageBarTitle>{move || errors_summary(&errors.get())}</MessageBarTitle>
                            <MessageBarBody>
                                {move || errors
                                    .get()
                                    .iter()
                                    .map(|(key, _)| field_label(key))
                                    .collect::<Vec<_>>()
                                    .join(", ")}
                            </MessageBarBody>
                        </MessageBar>
                    </div>
                </Show>

                <Flex vertical=true gap=SpacingSize::Size240.flex_gap()>
                    <div id="chronon-job-create-basic">
                    <BasicInfoSection
                        job_name=job_name
                        selected_script=selected_script
                        scripts_res=scripts_res
                        errors=errors_signal
                    />
                    </div>

                    <Show when=move || scripts_res.get().and_then(Result::ok).is_some()>
                        <div id="chronon-job-create-params">
                        <ParametersSection
                            selected_script=selected_script
                            scripts=scripts.get()
                            param_signals=param_signals
                            param_errors=param_errors
                            bindings=bindings
                            binding_on=is_child
                            sample=sample
                            drawer_open=drawer_open
                            active=active_param
                        />
                        </div>
                    </Show>

                    <div id="chronon-job-create-schedule">
                    <ScheduleSection
                        schedule_type=schedule_type
                        cron_expression=cron_expression
                        timezone=timezone
                        preview=preview
                        run_once=run_once
                        errors=errors_signal
                        child=child
                    />
                    </div>

                    <div id="chronon-job-create-sharding">
                    <ShardingCard
                        values=sharding
                        runs_at_once=Signal::derive(move || concurrency.parsed().unwrap_or(1))
                    />
                    </div>

                    <div id="chronon-job-create-concurrency">
                    <ConcurrencyFields
                        values=concurrency
                        always_queues=Signal::derive(move || sharding.enabled.get())
                    />
                    </div>

                    <div id="chronon-job-create-owned-by">
                    <OwnedBySection owned_by=owned_by />
                    </div>

                    <div id="chronon-job-create-advanced">
                    <AdvancedOptionsSection
                        show_advanced=show_advanced
                        timeout_seconds=timeout_seconds
                        max_retries=max_retries
                        pool=pool
                    />
                    </div>

                    <ActionsSection
                        on_cancel=on_cancel
                        on_create=on_create
                        create_loading=create_loading
                        blocked=Signal::derive(move || {
                            concurrency.parsed().is_err()
                                || sharding.blocked()
                                || (is_child.get() && child.no_parents())
                        })
                    />
                    <RunValuesDrawer
                        open=drawer_open
                        sample=sample
                        on_pick=Callback::new(move |name: String| pick_run_value(bindings, active_param, &name))
                    />
                    {move || create_error.get().map(|e| view! { <crate::errors::ErrorBar error=e /> })}
                </Flex>
            </Flex>
            </div>
        </ContentContainer>
    }
}
