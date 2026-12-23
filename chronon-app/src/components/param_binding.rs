//! Parameters of a job a parent spawns: each one is a fixed value or a run value.
//!
//! "From the run" writes `{name}` into the job's params, and Chronon fills it in when it
//! creates each child run. The hint under a bound parameter says what child 7 of the
//! parent's last set would get, and the bar under the list previews that child's whole
//! parameters. A `#[bind]` parameter starts on From the run with its signature binding.

use std::collections::{BTreeMap, HashMap};

use leptos::prelude::*;
use orbital::components::{Body1Strong, Caption1, FormHint, SpacingSize};
use orbital::primitives::{
    Button, ButtonAppearance, Combobox, ComboboxBind, ComboboxOption, Divider, Field, Flex,
    FlexAlign, FlexJustify, MessageBar, MessageBarBody, MessageBarIntent, OptionBind, Radio,
    RadioGroup, RadioGroupBind,
};

use crate::components::FieldErrorSlot;
use crate::pages::job_create::components::typed_param_control;
use crate::pages::job_create::form_state::{build_create_params_by_field, param_type_words};
use crate::server::{ParentRunSample, ScriptParam};

const FIXED: &str = "fixed";
const FROM_RUN: &str = "run";

/// One parameter's choice: a fixed value, or the run value it's bound to.
#[derive(Clone, Copy)]
pub struct ParamBinding {
    /// `fixed` or `run`, as the `RadioGroup` holds it.
    pub mode: RwSignal<Option<String>>,
    /// Run value name typed or picked, such as `child.index`.
    pub name: RwSignal<String>,
    /// The Combobox's picked option.
    pub picked: RwSignal<Vec<String>>,
}

impl ParamBinding {
    /// A binding to `name`, or a fixed value when `name` is `None`.
    #[must_use]
    pub fn new(name: Option<String>) -> Self {
        let mode = if name.is_some() { FROM_RUN } else { FIXED };
        let name = name.unwrap_or_default();
        Self {
            mode: RwSignal::new(Some(mode.to_string())),
            picked: RwSignal::new(if name.is_empty() {
                Vec::new()
            } else {
                vec![name.clone()]
            }),
            name: RwSignal::new(name),
        }
    }

    /// True on From the run.
    #[must_use]
    pub fn is_from_run(&self) -> bool {
        self.mode.get().as_deref() == Some(FROM_RUN)
    }

    /// Bind to `name` (the drawer's pick).
    pub fn bind_to(&self, name: &str) {
        self.mode.set(Some(FROM_RUN.to_string()));
        self.name.set(name.to_string());
        self.picked.set(vec![name.to_string()]);
    }
}

/// Bindings per parameter name.
pub type Bindings = HashMap<String, ParamBinding>;

/// Starting bindings: the stored `{name}` when the job already binds the parameter, else the
/// script's `#[bind]` name, else a fixed value.
#[must_use]
pub fn seed_bindings(params: &[ScriptParam], current: Option<&serde_json::Value>) -> Bindings {
    params
        .iter()
        .map(|p| {
            let stored = current
                .and_then(|c| c.get(&p.name))
                .and_then(chronon_backend::binding_of);
            (
                p.name.clone(),
                ParamBinding::new(stored.or_else(|| p.bind.clone())),
            )
        })
        .collect()
}

/// The params JSON with bound parameters written as `{name}` and fixed ones typed.
///
/// With `bound_on` false every parameter is fixed. Errors are keyed by parameter name.
///
/// # Errors
///
/// Each fixed value that doesn't fit its type, and each bound parameter with no run value.
pub fn build_params_with_bindings(
    params: &[ScriptParam],
    values: &HashMap<String, String>,
    bindings: &Bindings,
    bound_on: bool,
) -> Result<serde_json::Value, HashMap<String, String>> {
    let is_bound = |p: &ScriptParam| {
        bound_on
            && bindings
                .get(&p.name)
                .is_some_and(|b| b.mode.get_untracked().as_deref() == Some(FROM_RUN))
    };
    let fixed: Vec<ScriptParam> = params.iter().filter(|p| !is_bound(p)).cloned().collect();
    let mut errors = HashMap::new();
    let mut object = match build_create_params_by_field(&fixed, values) {
        Ok(serde_json::Value::Object(map)) => map,
        Ok(_) => serde_json::Map::new(),
        Err(by_field) => {
            errors = by_field;
            serde_json::Map::new()
        }
    };
    for p in params.iter().filter(|p| is_bound(p)) {
        let name = bindings
            .get(&p.name)
            .map(|b| b.name.get_untracked())
            .unwrap_or_default();
        if name.trim().is_empty() {
            errors.insert(p.name.clone(), "Choose a run value.".to_string());
        } else {
            object.insert(
                p.name.clone(),
                serde_json::Value::String(chronon_backend::run_value_template(&name)),
            );
        }
    }
    if errors.is_empty() {
        Ok(serde_json::Value::Object(object))
    } else {
        Err(errors)
    }
}

/// Run value names the Combobox offers: the catalog, plus the parent's params and outputs
/// from its last run.
fn offered_names(sample: Option<&ParentRunSample>) -> Vec<String> {
    let mut names: Vec<String> = chronon_backend::pickable_run_values()
        .into_iter()
        .map(str::to_string)
        .collect();
    if let Some(sample) = sample {
        for (prefix, source) in [
            ("parent.params", &sample.params),
            ("parent.output", &sample.outputs),
        ] {
            for name in chronon_backend::flatten_run_values(source).into_keys() {
                names.push(format!("{prefix}.{name}"));
            }
        }
    }
    names
}

/// The whole preview line: `part 6, parts 50, batch_size 500.`
fn preview_line(
    params: &[ScriptParam],
    values: &HashMap<String, RwSignal<String>>,
    bindings: &Bindings,
    preview: &BTreeMap<String, serde_json::Value>,
) -> String {
    let parts: Vec<String> = params
        .iter()
        .map(|p| {
            let bound = bindings.get(&p.name).filter(|b| b.is_from_run());
            let value = bound.map_or_else(
                || values.get(&p.name).map(|s| s.get()).unwrap_or_default(),
                |b| {
                    chronon_backend::preview_value(preview, &b.name.get())
                        .unwrap_or_else(|| format!("{{{}}}", b.name.get().trim()))
                },
            );
            format!("{} {value}", p.name)
        })
        .collect();
    format!(
        "{}. Values from the parent come from its last run.",
        parts.join(", ")
    )
}

/// One field per parameter with Fixed value / From the run, the hint for child 7, and the
/// preview bar. The Run values button opens the drawer; `active` names the parameter the
/// drawer's pick fills.
#[component]
#[allow(clippy::too_many_lines)]
pub fn ParamBindingFields(
    /// Declared parameters, in order.
    #[prop(into)]
    params: Signal<Vec<ScriptParam>>,
    /// Fixed-value text per parameter.
    values: RwSignal<HashMap<String, RwSignal<String>>>,
    /// Binding per parameter.
    bindings: RwSignal<Bindings>,
    /// Error per parameter.
    errors: RwSignal<HashMap<String, String>>,
    /// The parent's last run, for the hints; `None` when it hasn't run.
    #[prop(into)]
    sample: Signal<Option<ParentRunSample>>,
    /// Opens the Run values drawer.
    drawer_open: RwSignal<bool>,
    /// The parameter the drawer's pick fills.
    active: RwSignal<Option<String>>,
) -> impl IntoView {
    let preview = Memo::new(move |_| {
        sample
            .get()
            .map(|s| chronon_backend::preview_child_values(&s))
            .unwrap_or_default()
    });
    let child_label = Memo::new(move |_| {
        sample
            .get()
            .map(|s| chronon_backend::preview_child_label(&s))
    });

    view! {
        <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
            <Flex justify=FlexJustify::SpaceBetween align=FlexAlign::Center>
                <Caption1>"Set each one to a fixed value or to a value from the run."</Caption1>
                <div data-testid="run-values-button">
                    <Button
                        appearance=ButtonAppearance::Secondary
                        on_click=Callback::new(move |_| drawer_open.set(true))
                    >
                        "Run values"
                    </Button>
                </div>
            </Flex>
            {move || {
                let list = params.get();
                let count = list.len();
                list.into_iter()
                    .enumerate()
                    .filter_map(|(i, param)| {
                        let name = param.name.clone();
                        let text = values.with(|m| m.get(&name).copied())?;
                        let binding = bindings.with(|m| m.get(&name).copied())?;
                        let error_name = name.clone();
                        let error = Signal::derive(move || errors.with(|e| e.get(&error_name).cloned()));
                        let focus_name = name.clone();
                        let words = param_type_words(&param.param_type);
                        let testid = format!("param-{name}");
                        let radio_name = format!("param_source_{name}");
                        let source_id = format!("param-{name}-source");
                        let run_value_id = format!("param-{name}-run-value");
                        let hint_id = format!("param-{name}-hint");
                        let fixed_param = StoredValue::new(param.clone());
                        // The Combobox clears its text on blur unless an option is picked, so
                        // a typed name counts as picked; the server checks it on save.
                        Effect::new(move |_| {
                            let typed = binding.name.get();
                            if !typed.trim().is_empty()
                                && binding.picked.with_untracked(|p| p.as_slice() != [typed.as_str()])
                            {
                                binding.picked.set(vec![typed]);
                            }
                        });
                        let offered = StoredValue::new(offered_names(sample.get_untracked().as_ref()));
                        let hint = move || {
                            let bound = binding.name.get();
                            let bound = bound.trim();
                            if bound.is_empty() {
                                return view! { <FormHint>"Pick a run value, or type its name."</FormHint> }.into_any();
                            }
                            match (child_label.get(), chronon_backend::preview_value(&preview.get(), bound)) {
                                (Some(label), Some(value)) => view! {
                                    <FormHint>{format!("{label} gets ")}<Body1Strong>{value}</Body1Strong>"."</FormHint>
                                }.into_any(),
                                (Some(_), None) => view! {
                                    <FormHint>"Filled in when each child run is created."</FormHint>
                                }.into_any(),
                                (None, _) => view! {
                                    <FormHint>"Each child gets its own value when the parent spawns it."</FormHint>
                                }.into_any(),
                            }
                        };
                        Some(view! {
                            <div
                                data-testid=testid
                                on:focusin=move |_| active.set(Some(focus_name.clone()))
                            >
                                <Flex vertical=true gap=SpacingSize::Size80.flex_gap()>
                                    <Flex align=FlexAlign::Center gap=SpacingSize::Size80.flex_gap()>
                                        <Body1Strong>{name.clone()}</Body1Strong>
                                        <Caption1>{words}</Caption1>
                                    </Flex>
                                    <div data-testid=source_id>
                                        <RadioGroup bind=RadioGroupBind {
                                            value: OptionBind::Signal(binding.mode),
                                            name: radio_name.into(),
                                            ..Default::default()
                                        }>
                                            <Radio value=FIXED label="Fixed value" />
                                            <Radio value=FROM_RUN label="From the run" />
                                        </RadioGroup>
                                    </div>
                                    <Show
                                        when=move || binding.is_from_run()
                                        fallback=move || {
                                            let control = fixed_param.with_value(|p| typed_param_control(p, text));
                                            view! {
                                                <Field label="Value" required=fixed_param.with_value(|p| p.required)>
                                                    {control}
                                                    <FieldErrorSlot error=error />
                                                </Field>
                                            }
                                        }
                                    >
                                        <div data-testid=run_value_id.clone()>
                                            <Field label="Run value" required=true>
                                                <Combobox bind=ComboboxBind::new(binding.name, binding.picked)>
                                                    {offered
                                                        .get_value()
                                                        .into_iter()
                                                        .map(|n| view! { <ComboboxOption text=n /> })
                                                        .collect_view()}
                                                </Combobox>
                                                <FieldErrorSlot error=error />
                                            </Field>
                                        </div>
                                        <div data-testid=hint_id.clone()>{hint}</div>
                                    </Show>
                                </Flex>
                            </div>
                            {(i + 1 < count).then(|| view! { <Divider /> })}
                        })
                    })
                    .collect_view()
            }}
            {move || {
                let any_bound = bindings.with(|m| m.values().any(ParamBinding::is_from_run));
                (any_bound && sample.get().is_some()).then(|| {
                    let line = preview_line(&params.get(), &values.get(), &bindings.get(), &preview.get());
                    view! {
                        <div data-testid="param-preview">
                            <MessageBar intent=MessageBarIntent::Info>
                                <MessageBarBody>{line}</MessageBarBody>
                            </MessageBar>
                        </div>
                    }
                })
            }}
        </Flex>
    }
}
