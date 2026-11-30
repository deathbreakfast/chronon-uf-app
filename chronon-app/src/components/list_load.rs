//! A server list's load error, shown in place of its rows with Try again.
//!
//! The `DataTable` clears its rows when a page request fails, which would read as an empty
//! list. [`ListLoad::wrap`] records the failure next to the fetcher, the table's empty and
//! no-results views show [`ListLoadError`] while it's set, and Try again bumps the table's
//! `refresh_signal`. The table stays mounted, so search and filters are kept.

use std::sync::Arc;

use leptos::prelude::*;
use orbital::primitives::{
    Button, ButtonAppearance, MessageBar, MessageBarActions, MessageBarBody, MessageBarIntent,
    MessageBarTitle, PageFetcher,
};
use orbital_paging::PageRequest;

use crate::errors::{classify, friendly_error, ErrorClass, FriendlyError};

/// The last load error of one server list and the counter Try again bumps.
#[derive(Clone, Copy)]
pub struct ListLoad {
    /// The last page request's failure, cleared by the next success.
    pub error: RwSignal<Option<(ErrorClass, FriendlyError)>>,
    /// Pass to the `DataTable`'s `refresh_signal`; Try again counts it up.
    pub refresh: RwSignal<u32>,
}

impl ListLoad {
    /// A list that hasn't failed.
    #[must_use]
    pub fn new() -> Self {
        Self {
            error: RwSignal::new(None),
            refresh: RwSignal::new(0),
        }
    }

    /// `fetcher`, recording each failure and clearing it on the next success.
    #[must_use]
    pub fn wrap(self, fetcher: PageFetcher) -> PageFetcher {
        let error = self.error;
        Arc::new(move |request: PageRequest| {
            let fetch = fetcher(request);
            Box::pin(async move {
                let result = fetch.await;
                match &result {
                    Ok(_) => error.set(None),
                    Err(e) => error.set(Some((classify(&e.to_string()), friendly_error(e)))),
                }
                result
            })
        })
    }

    /// Fetch the same page again.
    pub fn retry(self) {
        self.refresh.update(|n| *n = n.wrapping_add(1));
    }
}

impl Default for ListLoad {
    fn default() -> Self {
        Self::new()
    }
}

/// "Couldn't load {what}" with why and Try again; nothing while the list loads fine.
///
/// `fallback` renders when there's no error, so the table's own empty or no-results view
/// still shows.
#[component]
pub fn ListLoadError(
    /// The list's load state.
    load: ListLoad,
    /// What the list holds, such as "jobs".
    what: &'static str,
    /// What to show when the last load worked.
    fallback: ViewFn,
) -> impl IntoView {
    move || match load.error.get() {
        Some((class, friendly)) => {
            let detail = if matches!(class, ErrorClass::Unavailable | ErrorClass::Other) {
                "Chronon's coordinator didn't answer, so this list may be out of date. Your filters are kept.".to_string()
            } else {
                format!("{} Your filters are kept.", friendly.detail)
            };
            view! {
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
                                    on_click=Callback::new(move |_| load.retry())
                                >
                                    "Try again"
                                </Button>
                            </div>
                        </MessageBarActions>
                    </MessageBar>
                </div>
            }
            .into_any()
        }
        None => fallback.run().into_any(),
    }
}
