//! A server list's load error, shown in the `DataTable`'s own error slot with Try again.
//!
//! When a page request fails the table clears its rows and shows its error slot in their
//! place; the toolbar, search and filters stay mounted. Put [`ListLoadErrorView`] inside
//! `<DataTableErrorView slot>`: it reads the failure from the table's state and Try again
//! fetches the same page again.

use leptos::prelude::*;
use orbital::primitives::{
    use_data_table_table_state, Button, ButtonAppearance, MessageBar, MessageBarActions,
    MessageBarBody, MessageBarIntent, MessageBarTitle,
};

use crate::errors::{classify, friendly_message, ErrorClass};

/// "Couldn't load {what}" with why and Try again, for the table's error slot.
#[component]
pub fn ListLoadErrorView(
    /// What the list holds, such as "jobs".
    what: &'static str,
) -> impl IntoView {
    let state = use_data_table_table_state();
    move || {
        let raw = state.load_error()?;
        let detail = if matches!(classify(&raw), ErrorClass::Unavailable | ErrorClass::Other) {
            "Chronon's coordinator didn't answer, so this list may be out of date. Your filters are kept.".to_string()
        } else {
            format!("{} Your filters are kept.", friendly_message(&raw).detail)
        };
        Some(view! {
            <div data-testid="chronon-list-load-error">
                <MessageBar intent=MessageBarIntent::Error>
                    <MessageBarBody>
                        <MessageBarTitle>{format!("Couldn't load {what}")}</MessageBarTitle>
                        {detail}
                    </MessageBarBody>
                    <MessageBarActions>
                        <div data-testid="chronon-list-load-retry">
                            <Button
                                appearance=ButtonAppearance::Secondary
                                on_click=Callback::new(move |_| state.retry_load())
                            >
                                "Try again"
                            </Button>
                        </div>
                    </MessageBarActions>
                </MessageBar>
            </div>
        })
    }
}
