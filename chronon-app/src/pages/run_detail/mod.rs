mod attempts;
mod child_params;
mod children_card;
mod content;
mod run_info_grid;
mod run_logs_display;
mod shard_progress;
mod skeleton;

pub use attempts::RunAttemptsCard;
pub use run_info_grid::RunInfoGrid;
pub use run_logs_display::RunLogsDisplay;

use content::RunDetailContent;
use leptos::prelude::*;
use orbital::components::{ContentContainer, EmptyState, EmptyStateCallToAction};
use orbital::primitives::Link;

use crate::live::{
    chronon_job_run_subscription, chronon_run_event_matches_run, ChrononJobRunLiveSource,
};
use crate::server::get_run_detail;
use skeleton::RunDetailPageSkeleton;
use uf_product::access::AccessDenied;

/// Run detail page.
/// What the run page shows; the body remounts only when this changes.
#[derive(Clone, PartialEq)]
enum Shown {
    Run(String),
    NotFound,
    Failed,
}

#[component]
pub fn ChrononRunDetailPage() -> impl IntoView {
    let params = leptos_router::hooks::use_params_map();
    let run_id = move || params.get().get("run_id").unwrap_or_default();

    let live = chronon_job_run_subscription();
    // A sharded run's Shards card reloads on any run event of its job.
    provide_context(live);
    let run_res = Resource::new(run_id, |id| async move { get_run_detail(id).await });

    let job_id_for_live = Memo::new(move |_| {
        run_res
            .get()
            .and_then(|r| r.ok().flatten())
            .map(|r| r.run.job_id)
            .filter(|id| !id.is_empty())
    });

    Effect::new(move |_| {
        let _ = live.trigger.get();
        let current_run = run_id();
        if current_run.is_empty() {
            return;
        }
        if let Some(ev) = live.latest_event.get() {
            if chronon_run_event_matches_run(&ev, &current_run) {
                run_res.refetch();
            }
        }
    });

    // Remount the body only when a different run (or no run) is shown; a refetch of the same
    // run updates it in place, so its cards and tables keep their state.
    let shown = Memo::new(move |_| {
        run_res.get().map(|r| match r {
            Ok(Some(d)) => Shown::Run(d.run.id),
            Ok(None) => Shown::NotFound,
            Err(_) => Shown::Failed,
        })
    });

    view! {
        <ChrononJobRunLiveSource
            job_id=Signal::derive(move || job_id_for_live.get())
            trigger=live.trigger
            latest_event=live.latest_event
        />
        <ContentContainer data_testid="chronon-run-detail">
            <Transition fallback=move || view! { <RunDetailPageSkeleton /> }>
                {move || shown.get().map(|s| match s {
                    Shown::Run(_) => view! { <RunDetailContent run_res=run_res /> }.into_any(),
                    Shown::NotFound => view! {
                        <div data-testid="chronon-run-not-found">
                            <EmptyState
                                message="Run not found"
                                description="The run may have been removed, or the link is wrong."
                            >
                                <EmptyStateCallToAction slot:call_to_action>
                                    <Link href="/chronon/runs">"Back to Runs"</Link>
                                </EmptyStateCallToAction>
                            </EmptyState>
                        </div>
                    }.into_any(),
                    Shown::Failed => run_res.get_untracked().and_then(Result::err).map_or_else(
                        || view! {
                            <crate::errors::ErrorBar error=crate::errors::FriendlyError::new("Couldn't load this run", "Try again in a moment.") />
                        }.into_any(),
                        |err| match crate::permissions::denied_resource(&err.to_string()) {
                            Some((resource, action)) => view! {
                                <div data-testid="chronon-run-denied">
                                    <AccessDenied
                                        resource=resource
                                        action=action
                                        purpose="see this run, its shards and its output"
                                    />
                                </div>
                            }.into_any(),
                            None => view! {
                                <crate::errors::ErrorBar error=crate::errors::friendly_error(&err) />
                            }.into_any(),
                        },
                    ),
                })}
            </Transition>
        </ContentContainer>
    }
}
