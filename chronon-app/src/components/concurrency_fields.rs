//! Runs at once and When all slots are busy, shared by the create and edit forms so the two
//! can't drift.

use leptos::prelude::*;
use orbital::components::{Body1, Card, CardContent, CardHeader, FormHint, SpacingSize, Subtitle2};
use orbital::primitives::{
    Field, Flex, Input, InputAppearance, InputType, OptionBind, Radio, RadioGroup, RadioGroupBind,
};

use crate::components::{chronon_card_content, FieldErrorSlot};
use crate::server::OnBusy;

/// Radio value for each [`OnBusy`] choice.
#[must_use]
pub const fn on_busy_key(on_busy: OnBusy) -> &'static str {
    match on_busy {
        OnBusy::Skip => "skip",
        OnBusy::QueueOne => "queue_one",
        OnBusy::Queue => "queue",
    }
}

/// The [`OnBusy`] a radio value stands for; Skip when nothing is picked.
#[must_use]
pub fn on_busy_from_key(key: Option<&str>) -> OnBusy {
    match key {
        Some("queue_one") => OnBusy::QueueOne,
        Some("queue") => OnBusy::Queue,
        _ => OnBusy::Skip,
    }
}

/// Signals behind [`ConcurrencyFields`].
#[derive(Clone, Copy)]
pub struct ConcurrencyValues {
    /// Runs at once as typed.
    pub runs_at_once: RwSignal<String>,
    /// Picked When all slots are busy radio value (see [`on_busy_key`]).
    pub on_busy: RwSignal<Option<String>>,
}

impl ConcurrencyValues {
    /// Signals seeded with a job's values.
    #[must_use]
    pub fn new(runs_at_once: u32, on_busy: OnBusy) -> Self {
        Self {
            runs_at_once: RwSignal::new(runs_at_once.to_string()),
            on_busy: RwSignal::new(Some(on_busy_key(on_busy).to_string())),
        }
    }

    /// Puts a job's values back into the signals.
    pub fn reset(&self, runs_at_once: u32, on_busy: OnBusy) {
        self.runs_at_once.set(runs_at_once.to_string());
        self.on_busy.set(Some(on_busy_key(on_busy).to_string()));
    }

    /// Runs at once, or the sentence the field shows.
    ///
    /// # Errors
    ///
    /// When the text isn't a whole number from 1 to 10.
    pub fn parsed(&self) -> Result<u32, String> {
        self.runs_at_once
            .with(|text| chronon_backend::parse_runs_at_once(text))
    }

    /// The picked When all slots are busy choice.
    #[must_use]
    pub fn on_busy_value(&self) -> OnBusy {
        self.on_busy.with(|key| on_busy_from_key(key.as_deref()))
    }
}

/// Card with Runs at once and When all slots are busy.
///
/// Child and shard jobs always queue, so `always_queues` swaps the radios for one line.
#[component]
pub fn ConcurrencyFields(
    /// The field signals.
    values: ConcurrencyValues,
    /// True for child and shard jobs.
    #[prop(into)]
    always_queues: Signal<bool>,
) -> impl IntoView {
    let (card_content_style, card_content_class) = chronon_card_content();
    let runs_error = Signal::derive(move || values.parsed().err());

    view! {
        <style>{card_content_style}</style>
        <div data-testid="concurrency-fields">
        <Card>
            <CardHeader>
                <Subtitle2>"Runs at once"</Subtitle2>
            </CardHeader>
            <CardContent class=card_content_class>
                <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                    <div data-testid="runs-at-once">
                        <Field label="Runs at once">
                            <Input
                                bind=values.runs_at_once
                                appearance=InputAppearance {
                                    input_type: Signal::from(InputType::Number),
                                    ..Default::default()
                                }
                                attr:min="1"
                                attr:max="10"
                            />
                            <FieldErrorSlot error=runs_error />
                        </Field>
                        <FormHint test_id="runs-at-once-hint">
                            "1 to 10. Counts every run of this job: scheduled, Run now, retries, children."
                        </FormHint>
                    </div>
                    {move || if always_queues.get() {
                        view! {
                            <div data-testid="on-busy-always-queues">
                                <Body1>
                                    "Runs past the limit wait for a slot. Children always queue; none are dropped."
                                </Body1>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <div data-testid="on-busy">
                                <Field label="When all slots are busy">
                                    <RadioGroup bind=RadioGroupBind {
                                        value: OptionBind::Signal(values.on_busy),
                                        name: "on_busy".into(),
                                        ..Default::default()
                                    }>
                                        <Radio
                                            value="skip"
                                            label="Skip it: The tick is skipped and recorded. Run now says the job is full."
                                        />
                                        <Radio
                                            value="queue_one"
                                            label="Queue one: One run waits; later ticks are skipped."
                                        />
                                        <Radio
                                            value="queue"
                                            label="Queue it: Every tick and Run now waits for a slot."
                                        />
                                    </RadioGroup>
                                </Field>
                            </div>
                        }.into_any()
                    }}
                </Flex>
            </CardContent>
        </Card>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::{on_busy_from_key, on_busy_key};
    use crate::server::OnBusy;

    #[test]
    fn on_busy_keys_round_trip_happy_path() {
        for on_busy in [OnBusy::Skip, OnBusy::QueueOne, OnBusy::Queue] {
            assert_eq!(on_busy_from_key(Some(on_busy_key(on_busy))), on_busy);
        }
    }

    #[test]
    fn on_busy_from_unknown_key_is_skip_sad() {
        assert_eq!(on_busy_from_key(None), OnBusy::Skip);
        assert_eq!(on_busy_from_key(Some("later")), OnBusy::Skip);
    }
}
