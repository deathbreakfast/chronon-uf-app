//! A sharded run's page: the Paused badge and Pause / Resume in the header, and a Shards
//! card with progress, counts, the cursor line and a table of shards. A shard run's page gets
//! a card with its range, resume point and attempts.
//!
//! The set loads on the client and reloads in place on live run events for the job, so the
//! card never falls back to its skeleton after the first load and selecting a shard row
//! navigates without reloading the page.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use leptos::prelude::*;
use leptos_router::hooks::use_navigate;
use leptos_router::NavigateOptions;
use orbital::components::{
    AutoGrid, Body1, Caption1, Caption2, Card, CardContent, CardHeader, CardSectionBorder,
    Skeleton, SkeletonItem, SkeletonItemSize, SpacingSize, StatCard, StatCardVariant, Subtitle2,
};
use orbital::primitives::{
    Badge, BadgeAppearance, BadgeColor, Button, ButtonAppearance, Code, ColumnType, DataTable,
    DataTableColumnDef, DataTableEmptyView, DataTableErrorView, DataTableEvents,
    DataTableHeaderChromeConfig, DataTableNoResultsView, DataTableSource, DataTableToolbarConfig,
    Flex, Grid, GridConfig, GridItem, MessageBar, MessageBarActions, MessageBarBody,
    MessageBarIntent, MessageBarTitle, PageFetcher, PagingMode, ProgressBar,
};
use orbital_data::{DataRecord, DataValue};
use orbital_paging::{Page, PageRequest};

use crate::components::{ListLoad, ListLoadError, RunStatusBadge};
use crate::errors::FriendlyError;
use crate::live::{chronon_run_event_matches_job, ChrononJobRunSubscription};
use crate::server::{
    get_shard_set, list_shard_runs, pause_set, resume_set, RunStatus, ShardRow, ShardRunFacts,
    ShardSetView,
};

/// Shards shown per table page.
const SHARDS_PAGE_SIZE: u32 = 20;

/// What a sharded run's page knows about its shard set.
#[derive(Clone, Copy)]
pub struct ShardSetState {
    /// True when the run is a sharded job's run; nothing loads or shows otherwise.
    pub enabled: bool,
    /// The sharded run's id.
    pub run_id: StoredValue<String>,
    /// The latest load, once one worked.
    pub view: RwSignal<Option<ShardSetView>>,
    /// The latest load's error, cleared by the next good one.
    pub error: RwSignal<Option<FriendlyError>>,
    /// Counted up to load again (live events, Try again, after Pause or Resume).
    pub refresh: RwSignal<u32>,
    /// Pause or Resume in flight.
    pub busy: RwSignal<bool>,
    /// Why the last Pause or Resume failed.
    pub action_error: RwSignal<Option<FriendlyError>>,
}

impl ShardSetState {
    /// Load again in place.
    pub fn reload(self) {
        self.refresh.update(|n| *n = n.wrapping_add(1));
    }

    /// Whether the set is paused, as last loaded.
    #[must_use]
    pub fn paused(self) -> bool {
        self.view.with(|v| v.as_ref().is_some_and(|v| v.paused))
    }
}

/// The shard set of run `run_id` of job `job_id`, loaded on the client when `enabled` and
/// reloaded on live events for the job.
#[must_use]
pub fn use_shard_set(run_id: String, job_id: String, enabled: bool) -> ShardSetState {
    let state = ShardSetState {
        enabled,
        run_id: StoredValue::new(run_id),
        view: RwSignal::new(None),
        error: RwSignal::new(None),
        refresh: RwSignal::new(0),
        busy: RwSignal::new(false),
        action_error: RwSignal::new(None),
    };
    if !enabled {
        return state;
    }
    Effect::new(move |_| {
        let _ = state.refresh.get();
        let id = state.run_id.get_value();
        leptos::task::spawn_local_scoped(async move {
            match get_shard_set(id).await {
                Ok(view) => {
                    state.error.set(None);
                    state.view.set(view);
                }
                Err(err) => state.error.set(Some(crate::errors::friendly_error(&err))),
            }
        });
    });
    if let Some(live) = use_context::<ChrononJobRunSubscription>() {
        Effect::new(move |_| {
            let _ = live.trigger.get();
            let matches = live.latest_event.with(|ev| {
                ev.as_ref()
                    .is_some_and(|ev| chronon_run_event_matches_job(ev, &job_id))
            });
            if matches {
                state.reload();
            }
        });
    }
    state
}

/// The run's status badge, or Paused while its shard set is paused.
#[component]
pub fn ShardStatusBadge(
    /// The page's shard set.
    state: ShardSetState,
    /// The run's own status.
    status: Memo<Option<RunStatus>>,
) -> impl IntoView {
    move || {
        if state.enabled && state.paused() {
            view! {
                <span data-testid="shard-set-paused-badge">
                    <Badge appearance=BadgeAppearance::Tint color=BadgeColor::Warning>"Paused"</Badge>
                </span>
            }
            .into_any()
        } else {
            status
                .get()
                .map(|s| view! { <RunStatusBadge status=s /> })
                .into_any()
        }
    }
}

/// The line under the header while the shard set is paused.
#[component]
pub fn ShardSetCaption(
    /// The page's shard set.
    state: ShardSetState,
) -> impl IntoView {
    let caption = move || {
        state
            .view
            .with(|v| v.as_ref().map(|v| v.paused_caption.clone()))
            .filter(|c| !c.is_empty())
    };
    move || {
        caption().map(|c| {
            view! { <div data-testid="shard-set-caption"><Caption1>{c}</Caption1></div> }
        })
    }
}

/// Pause or Resume for the shard set, for readers with Edit on the job, while the run goes.
#[component]
pub fn ShardSetActions(
    /// The page's shard set.
    state: ShardSetState,
    /// The run's own status.
    status: Memo<Option<RunStatus>>,
) -> impl IntoView {
    let show = move || {
        let going = matches!(status.get(), Some(RunStatus::Running | RunStatus::Pending));
        state.enabled
            && state.view.with(|v| {
                v.as_ref()
                    .is_some_and(|v| v.can_pause && (going || v.paused))
            })
    };
    let on_click = Callback::new(move |_| {
        if state.busy.get_untracked() {
            return;
        }
        let resume = state.paused();
        let id = state.run_id.get_value();
        state.busy.set(true);
        state.action_error.set(None);
        leptos::task::spawn_local_scoped(async move {
            let result = if resume {
                resume_set(id).await
            } else {
                pause_set(id).await
            };
            if let Err(err) = result {
                state
                    .action_error
                    .set(Some(crate::errors::friendly_error(&err)));
            }
            state.busy.set(false);
            state.reload();
        });
    });
    view! {
        <Show when=show fallback=|| ()>
            <div data-testid="shard-set-toggle">
                <Button
                    appearance=ButtonAppearance::Secondary
                    disabled=Signal::derive(move || state.busy.get())
                    on_click=on_click
                >
                    {move || if state.paused() { "Resume" } else { "Pause" }}
                </Button>
            </div>
        </Show>
    }
}

/// The Shards card: a failed shard's warning, progress, counts, the cursor line and the
/// table of shards.
#[allow(clippy::too_many_lines)]
#[component]
pub fn ShardProgressCard(
    /// The page's shard set.
    state: ShardSetState,
) -> impl IntoView {
    if !state.enabled {
        return ().into_any();
    }
    let loaded = move || state.view.with(Option::is_some);
    let field = move |f: fn(&ShardSetView) -> String| {
        Signal::derive(move || state.view.with(|v| v.as_ref().map(f).unwrap_or_default()))
    };
    let progress =
        Signal::derive(move || state.view.with(|v| v.as_ref().map_or(0.0, |v| v.progress)));
    let failed = Memo::new(move |_| state.view.with(|v| v.as_ref().map_or(0, |v| v.failed)));
    let notice = Memo::new(move |_| {
        state
            .view
            .with(|v| v.as_ref().and_then(|v| v.failed_notice.clone()))
    });
    let table_refresh = Signal::derive(move || state.refresh.get());
    let run_id = state.run_id.get_value();

    view! {
        <div id="chronon-run-detail-shards" data-testid="chronon-shards-card">
        <Card>
            <CardHeader><Subtitle2>"Shards"</Subtitle2></CardHeader>
            <CardSectionBorder />
            <CardContent>
                <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                    {move || state.error.get().map(|e| view! {
                        <div data-testid="shards-load-error">
                            <MessageBar intent=MessageBarIntent::Error>
                                <MessageBarBody>
                                    <MessageBarTitle>"Couldn't load shards"</MessageBarTitle>
                                    {e.detail}
                                </MessageBarBody>
                                <MessageBarActions>
                                    <Button
                                        appearance=ButtonAppearance::Secondary
                                        on_click=Callback::new(move |_| state.reload())
                                    >
                                        "Try again"
                                    </Button>
                                </MessageBarActions>
                            </MessageBar>
                        </div>
                    })}
                    {move || state.action_error.get().map(|e| view! {
                        <crate::errors::ErrorBar error=e testid="shard-set-action-error" />
                    })}
                    <Show
                        when=loaded
                        fallback=move || view! {
                            <Show when=move || state.error.with(Option::is_none)>
                                <ShardProgressSkeleton />
                            </Show>
                        }
                    >
                        {move || notice.get().map(|n| view! {
                            <div data-testid="shard-failed-notice">
                                <MessageBar intent=MessageBarIntent::Warning>
                                    <MessageBarBody>
                                        <MessageBarTitle>{n.title}</MessageBarTitle>
                                        {n.body}
                                    </MessageBarBody>
                                </MessageBar>
                            </div>
                        })}
                        <div data-testid="shard-progress">
                            <ProgressBar value=progress />
                        </div>
                        <div data-testid="shard-stats">
                            <AutoGrid min="12rem">
                                <div data-testid="shard-stat-done">
                                    <StatCard
                                        label=field(|v| v.done_label.clone())
                                        value=field(|v| v.done.to_string())
                                    />
                                </div>
                                <div data-testid="shard-stat-running">
                                    <StatCard label="Running" value=field(|v| v.running.to_string()) />
                                </div>
                                <div data-testid="shard-stat-failed">
                                    {move || {
                                        let variant = (failed.get() > 0).then_some(StatCardVariant::Danger);
                                        view! {
                                            <StatCard
                                                label="Failed"
                                                value=field(|v| v.failed.to_string())
                                                variant=variant.unwrap_or_default()
                                            />
                                        }
                                    }}
                                </div>
                                <div data-testid="shard-stat-furthest">
                                    <StatCard
                                        label=field(|v| v.furthest_label.clone())
                                        value=field(|v| v.furthest_value.clone())
                                    />
                                </div>
                            </AutoGrid>
                        </div>
                        <div data-testid="shard-cursor-line">
                            <Caption1>{move || field(|v| v.cursor_line.clone()).get()}</Caption1>
                        </div>
                        <ShardTable run_id=run_id.clone() refresh=table_refresh />
                    </Show>
                </Flex>
            </CardContent>
        </Card>
        </div>
    }
    .into_any()
}

#[component]
fn ShardProgressSkeleton() -> impl IntoView {
    view! {
        <div data-testid="shards-loading">
            <Skeleton>
                <Flex vertical=true gap=SpacingSize::Size120.flex_gap()>
                    <SkeletonItem size=Signal::from(SkeletonItemSize::S16) />
                    <SkeletonItem size=Signal::from(SkeletonItemSize::S32) />
                    <SkeletonItem size=Signal::from(SkeletonItemSize::S32) />
                </Flex>
            </Skeleton>
        </div>
    }
}

const fn status_key(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Pending => "pending",
        RunStatus::Running => "running",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
        RunStatus::Refused => "refused",
    }
}

fn status_from_key(key: &str) -> RunStatus {
    match key {
        "running" => RunStatus::Running,
        "completed" => RunStatus::Completed,
        "failed" => RunStatus::Failed,
        "cancelled" => RunStatus::Cancelled,
        "refused" => RunStatus::Refused,
        _ => RunStatus::Pending,
    }
}

fn shard_to_record(row: ShardRow) -> DataRecord {
    let fields = HashMap::from([
        ("shard".to_string(), DataValue::Text(row.number.to_string())),
        ("range".to_string(), DataValue::Text(row.range)),
        (
            "result".to_string(),
            DataValue::Text(status_key(row.result).to_string()),
        ),
        (
            "attempts".to_string(),
            DataValue::Text(row.attempts.to_string()),
        ),
        ("checkpoint".to_string(), DataValue::Text(row.checkpoint)),
    ]);
    DataRecord::new(row.run_id, fields)
}

fn shards_fetcher(run_id: String) -> PageFetcher {
    Arc::new(move |request: PageRequest| {
        let run_id = run_id.clone();
        Box::pin(async move {
            let page = list_shard_runs(run_id, request).await?;
            Ok(Page {
                items: page.items.into_iter().map(shard_to_record).collect(),
                has_more: page.has_more,
                total_count: page.total_count,
                next_request_offset: page.next_request_offset,
                next_cursor: page.next_cursor,
            })
        }) as Pin<Box<dyn Future<Output = Result<Page<DataRecord>, ServerFnError>> + Send>>
    })
}

fn shard_columns() -> Vec<DataTableColumnDef> {
    let text = |key: &'static str, testid: &'static str| {
        Arc::new(move |record: DataRecord| {
            let value = record
                .get(key)
                .map(DataValue::display_string)
                .unwrap_or_default();
            view! { <span data-testid=testid><Body1>{value}</Body1></span> }.into_any()
        })
    };
    let result_view = Arc::new(|record: DataRecord| {
        let key = record
            .get("result")
            .map(DataValue::display_string)
            .unwrap_or_default();
        view! {
            <span data-testid="shard-result"><RunStatusBadge status=status_from_key(&key) /></span>
        }
        .into_any()
    });
    let checkpoint_view = Arc::new(|record: DataRecord| {
        let value = record
            .get("checkpoint")
            .map(DataValue::display_string)
            .unwrap_or_default();
        view! {
            <span data-testid="shard-checkpoint-cell">
                {if value.is_empty() {
                    view! { <Body1>"\u{2014}"</Body1> }.into_any()
                } else {
                    view! { <Code text=value /> }.into_any()
                }}
            </span>
        }
        .into_any()
    });
    vec![
        DataTableColumnDef::new("shard", "Shard")
            .with_sortable(false)
            .with_cell_view(text("shard", "shard-number")),
        DataTableColumnDef::new("range", "Range")
            .with_sortable(false)
            .with_cell_view(text("range", "shard-range")),
        DataTableColumnDef::new("result", "Result")
            .with_col_type(ColumnType::SingleSelect)
            .with_sortable(false)
            .with_cell_view(result_view),
        DataTableColumnDef::new("attempts", "Attempts").with_sortable(false),
        DataTableColumnDef::new("checkpoint", "Last checkpoint")
            .with_sortable(false)
            .with_cell_view(checkpoint_view),
    ]
}

/// The shards, one row per shard, failed first. Selecting a row opens that shard's run.
#[component]
fn ShardTable(run_id: String, refresh: Signal<u32>) -> impl IntoView {
    let navigate = use_navigate();
    let on_row_click = Callback::new(move |(id,): (String,)| {
        navigate(
            &chronon_backend::chronon_run_path(&id),
            NavigateOptions::default(),
        );
    });
    let load = ListLoad::new();
    let data_source = DataTableSource::Server {
        fetcher: load.wrap(shards_fetcher(run_id)),
        page_size: SHARDS_PAGE_SIZE,
    };
    let table_refresh = Signal::derive(move || refresh.get().wrapping_add(load.refresh.get()));
    let events = DataTableEvents {
        on_row_click: Some(on_row_click),
        ..Default::default()
    };
    let toolbar = DataTableToolbarConfig {
        quick_search: false,
        filter_panel: false,
        column_picker: false,
        pivot: false,
        export_menu: false,
    };
    let header_chrome = DataTableHeaderChromeConfig {
        column_menu: false,
        column_filter_button: false,
        column_hide: false,
        show_table_grid: true,
    };
    view! {
        <div data-testid="shards-table">
            <DataTable
                data_source=data_source
                paging=PagingMode::Paged
                max_height=520.0
                columns=shard_columns()
                sortable=false
                toolbar_config=toolbar
                header_chrome=header_chrome
                events=events
                refresh_signal=table_refresh
            >
                <DataTableEmptyView slot>
                    <ListLoadError load=load what="shards" fallback=ViewFn::from(|| view! {
                        <MessageBar intent=MessageBarIntent::Info>
                            <MessageBarBody>"No shards yet. The first ones start when a slot is free."</MessageBarBody>
                        </MessageBar>
                    }) />
                </DataTableEmptyView>
                <DataTableNoResultsView slot>
                    <ListLoadError load=load what="shards" fallback=ViewFn::from(|| ()) />
                </DataTableNoResultsView>
                <DataTableErrorView slot>
                    <ListLoadError load=load what="shards" fallback=ViewFn::from(|| ()) />
                </DataTableErrorView>
            </DataTable>
        </div>
    }
}

/// A shard run's range, resume point, attempts and run id.
#[component]
pub fn ShardRunCard(
    /// The shard's facts.
    facts: ShardRunFacts,
    /// The shard run's id.
    run_id: String,
) -> impl IntoView {
    let row = |label: &'static str, testid: &'static str, value: AnyView| {
        view! {
            <GridItem><Caption2>{label}</Caption2></GridItem>
            <GridItem><div data-testid=testid>{value}</div></GridItem>
        }
    };
    view! {
        <div id="chronon-run-detail-shard" data-testid="chronon-shard-run-card">
        <Card>
            <CardContent>
                <Grid config=GridConfig::with_gaps(2, 16, 8)>
                    {row("Range", "shard-run-range", view! { <Body1>{facts.range}</Body1> }.into_any())}
                    {row("Resumes from", "shard-run-resumes-from", view! { <Code text=facts.resumes_from /> }.into_any())}
                    {row("Attempts", "shard-run-attempts", view! { <Body1>{facts.attempts}</Body1> }.into_any())}
                    {row("Run id", "shard-run-id", view! { <Code text=run_id /> }.into_any())}
                </Grid>
            </CardContent>
        </Card>
        </div>
    }
}
