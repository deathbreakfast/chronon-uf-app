//! Shards card: the cursor field a sharded job walks, its order, rows per shard, checkpoint
//! interval and what happens when a shard fails, with how many shards that makes. Shared by
//! the create and edit forms.

use leptos::prelude::*;
use orbital::components::{Card, CardContent, CardHeader, FormHint, SpacingSize, Subtitle2};
use orbital::primitives::{
    Field, Flex, FlexWrap, Input, InputAppearance, InputType, MessageBar, MessageBarBody,
    MessageBarIntent, Select, Switch,
};

use crate::components::{chronon_card_content, FieldErrorSlot};
use crate::server::{
    list_cursor_sources, Cursor, CursorFieldOption, CursorOrder, OnShardFailure, Sharding,
};

/// Signals behind [`ShardingCard`].
#[derive(Clone, Copy)]
pub struct ShardingValues {
    /// Whether the job walks a cursor in shards.
    pub enabled: RwSignal<bool>,
    /// Picked cursor field.
    pub field: RwSignal<String>,
    /// `ascending` or `descending`.
    pub order: RwSignal<String>,
    /// Rows per shard as typed.
    pub rows: RwSignal<String>,
    /// Checkpoint every, as typed.
    pub checkpoint: RwSignal<String>,
    /// Picked failure rule (see [`chronon_backend::on_shard_failure_key`]).
    pub on_failure: RwSignal<String>,
    /// The cursor fields the host offers, once loaded.
    pub fields: RwSignal<Vec<CursorFieldOption>>,
    /// Why the last save refused the cursor field, until the field changes.
    pub save_error: RwSignal<Option<String>>,
}

impl ShardingValues {
    /// A job that isn't sharded, with the form's starting values for when it becomes one.
    #[must_use]
    pub fn new() -> Self {
        Self {
            enabled: RwSignal::new(false),
            field: RwSignal::new(String::new()),
            order: RwSignal::new("ascending".to_string()),
            rows: RwSignal::new("5000".to_string()),
            checkpoint: RwSignal::new("500".to_string()),
            on_failure: RwSignal::new(
                chronon_backend::on_shard_failure_key(OnShardFailure::PauseAfterRetries)
                    .to_string(),
            ),
            fields: RwSignal::new(Vec::new()),
            save_error: RwSignal::new(None),
        }
    }

    /// Puts a job's shard settings back into the signals.
    pub fn reset(&self, sharding: Option<&Sharding>) {
        self.save_error.set(None);
        let Some(s) = sharding else {
            self.enabled.set(false);
            return;
        };
        self.enabled.set(true);
        self.field.set(s.cursor.field.clone());
        self.order.set(order_key(s.cursor.order).to_string());
        self.rows.set(s.rows_per_shard.to_string());
        self.checkpoint.set(s.checkpoint_every.to_string());
        self.on_failure
            .set(chronon_backend::on_shard_failure_key(s.on_shard_failure).to_string());
    }

    /// The Cursor field's error: the last save's refusal, no field, or an unindexed one.
    #[must_use]
    pub fn field_error(&self) -> Option<String> {
        if let Some(e) = self.save_error.get() {
            return Some(e);
        }
        let field = self.field.get();
        if field.is_empty() {
            return Some("Choose a cursor field.".to_string());
        }
        self.fields.with(|fields| {
            fields
                .iter()
                .find(|o| o.field == field)
                .filter(|o| !o.indexed)
                .map(|o| chronon_backend::not_indexed_text(&o.field))
        })
    }

    /// Rows per shard, or the sentence the field shows.
    ///
    /// # Errors
    ///
    /// When the text isn't a whole number in range.
    pub fn rows_parsed(&self) -> Result<u32, String> {
        self.rows
            .with(|text| chronon_backend::parse_rows_per_shard(text))
    }

    /// Checkpoint every, or the sentence the field shows.
    ///
    /// # Errors
    ///
    /// When the text isn't a whole number up to the rows per shard.
    pub fn checkpoint_parsed(&self) -> Result<u32, String> {
        let rows = self
            .rows_parsed()
            .unwrap_or(chronon_backend::MAX_ROWS_PER_SHARD);
        self.checkpoint
            .with(|text| chronon_backend::parse_checkpoint_every(text, rows))
    }

    /// True while the job is sharded and a field has an error: Create and Save stay off.
    #[must_use]
    pub fn blocked(&self) -> bool {
        self.enabled.get()
            && (self.field_error().is_some()
                || self.rows_parsed().is_err()
                || self.checkpoint_parsed().is_err())
    }

    /// The settings to save, or `None` for a job that isn't sharded or still has errors.
    #[must_use]
    pub fn value(&self) -> Option<Sharding> {
        if !self.enabled.get() || self.blocked() {
            return None;
        }
        Some(Sharding {
            cursor: Cursor {
                field: self.field.get(),
                order: if self.order.get() == "descending" {
                    CursorOrder::Descending
                } else {
                    CursorOrder::Ascending
                },
            },
            rows_per_shard: self.rows_parsed().ok()?,
            checkpoint_every: self.checkpoint_parsed().ok()?,
            on_shard_failure: chronon_backend::on_shard_failure_from_key(&self.on_failure.get()),
        })
    }
}

impl Default for ShardingValues {
    fn default() -> Self {
        Self::new()
    }
}

const fn order_key(order: CursorOrder) -> &'static str {
    match order {
        CursorOrder::Ascending => "ascending",
        CursorOrder::Descending => "descending",
    }
}

/// The Shards card.
///
/// With `show_switch` (the create form) a Switch turns sharding on; the edit form shows the
/// card only for a sharded job and leaves the switch out.
#[allow(clippy::too_many_lines)]
#[component]
pub fn ShardingCard(
    /// The field signals.
    values: ShardingValues,
    /// Runs at once as the form has it, for the estimate.
    #[prop(into)]
    runs_at_once: Signal<u32>,
    /// Whether to show the Walk a table in shards switch.
    #[prop(default = true)]
    show_switch: bool,
) -> impl IntoView {
    let (card_content_style, card_content_class) = chronon_card_content();
    let fields_res = Resource::new(|| (), |()| async { list_cursor_sources().await });

    // Keep the loaded fields for the checks, and start on the first indexed one.
    Effect::new(move |_| {
        if let Some(Ok(fields)) = fields_res.get() {
            if values.field.get_untracked().is_empty() {
                if let Some(first) = fields.iter().find(|o| o.indexed) {
                    values.field.set(first.field.clone());
                }
            }
            values.fields.set(fields);
        }
    });

    // A changed field clears the last save's refusal.
    Effect::new(move |prev: Option<String>| {
        let field = values.field.get();
        if prev.as_ref().is_some_and(|p| *p != field) {
            values.save_error.set(None);
        }
        field
    });

    let field_error = Signal::derive(move || {
        if values.enabled.get() && !values.fields.with(Vec::is_empty) {
            values.field_error()
        } else {
            values.save_error.get()
        }
    });
    let rows_error = Signal::derive(move || values.rows_parsed().err());
    let checkpoint_error = Signal::derive(move || values.checkpoint_parsed().err());
    let estimate = Signal::derive(move || {
        let field = values.field.get();
        let span = values
            .fields
            .with(|f| f.iter().find(|o| o.field == field).and_then(|o| o.span));
        let rows = values.rows_parsed().unwrap_or(1);
        chronon_backend::shard_estimate_text(span, rows, runs_at_once.get().max(1))
    });
    let hint = Signal::derive(move || {
        let field = values.field.get();
        values.fields.with(|f| {
            f.iter()
                .find(|o| o.field == field)
                .map(|o| o.hint.clone())
                .unwrap_or_default()
        })
    });

    view! {
        <style>{card_content_style}</style>
        <div data-testid="sharding-card">
        <Card>
            <CardHeader><Subtitle2>"Shards"</Subtitle2></CardHeader>
            <CardContent class=card_content_class>
                <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                    {show_switch.then(|| view! {
                        <div data-testid="sharding-switch">
                            <Switch bind=values.enabled label="Walk a table in shards" />
                        </div>
                        <FormHint>
                            "Chronon splits the table into ranges of a cursor field and runs the script once per range, picking up from its last checkpoint after a retry."
                        </FormHint>
                    })}
                    <Show when=move || values.enabled.get()>
                        <Transition fallback=|| ()>
                            {move || fields_res.get().map(|res| match res {
                                Ok(fields) => {
                                    cursor_field_view(values, fields, field_error, hint).into_any()
                                }
                                Err(err) => view! {
                                    <crate::errors::ErrorBar error=crate::errors::friendly_error(&err) />
                                }.into_any(),
                            })}
                        </Transition>
                        <Flex gap=SpacingSize::Size160.flex_gap() wrap=FlexWrap::Wrap>
                            <div data-testid="shard-order">
                                <Field label="Order">
                                    <Select bind=values.order>
                                        <option value="ascending">"Ascending"</option>
                                        <option value="descending">"Descending"</option>
                                    </Select>
                                </Field>
                            </div>
                            <div data-testid="shard-rows">
                                <Field label="Rows per shard">
                                    <Input
                                        bind=values.rows
                                        appearance=InputAppearance {
                                            input_type: Signal::from(InputType::Number),
                                            ..Default::default()
                                        }
                                        attr:min="1"
                                    />
                                    <FieldErrorSlot error=rows_error />
                                </Field>
                            </div>
                            <div data-testid="shard-checkpoint">
                                <Field label="Checkpoint every">
                                    <Input
                                        bind=values.checkpoint
                                        appearance=InputAppearance {
                                            input_type: Signal::from(InputType::Number),
                                            ..Default::default()
                                        }
                                        attr:min="0"
                                    />
                                    <FieldErrorSlot error=checkpoint_error />
                                </Field>
                                <FormHint>"Rows. A retried shard starts from its last checkpoint."</FormHint>
                            </div>
                        </Flex>
                        <div data-testid="shard-on-failure">
                            <Field label="If a shard fails after its retries">
                                <Select bind=values.on_failure>
                                    {[
                                        OnShardFailure::Continue,
                                        OnShardFailure::PauseAfterRetries,
                                        OnShardFailure::Stop,
                                    ].into_iter().map(|v| view! {
                                        <option value=chronon_backend::on_shard_failure_key(v)>
                                            {chronon_backend::on_shard_failure_label(v)}
                                        </option>
                                    }).collect_view()}
                                </Select>
                            </Field>
                        </div>
                        <div data-testid="shard-estimate">
                            <MessageBar intent=MessageBarIntent::Info>
                                <MessageBarBody>{move || estimate.get()}</MessageBarBody>
                            </MessageBar>
                        </div>
                    </Show>
                </Flex>
            </CardContent>
        </Card>
        </div>
    }
}

/// The Cursor field `Select` with its hint and error.
fn cursor_field_view(
    values: ShardingValues,
    fields: Vec<CursorFieldOption>,
    error: Signal<Option<String>>,
    hint: Signal<String>,
) -> impl IntoView {
    if fields.is_empty() {
        return view! {
            <div data-testid="shard-cursor-none">
                <MessageBar intent=MessageBarIntent::Warning>
                    <MessageBarBody>
                        "This host hasn't registered any cursor fields, so it can't run sharded jobs yet."
                    </MessageBarBody>
                </MessageBar>
            </div>
        }
        .into_any();
    }
    view! {
        <div data-testid="shard-cursor">
            <Field label="Cursor field">
                <Select bind=values.field>
                    {fields.into_iter().map(|o| {
                        let label = o.field.clone();
                        view! { <option value=o.field>{label}</option> }
                    }).collect_view()}
                </Select>
                <FieldErrorSlot error=error />
            </Field>
            <Show when=move || error.get().is_none() && !hint.get().is_empty()>
                <FormHint test_id="shard-cursor-hint">{move || hint.get()}</FormHint>
            </Show>
        </div>
    }
    .into_any()
}
