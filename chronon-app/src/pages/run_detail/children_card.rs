//! A parent run's children: one card per child set with its progress, counts, the child job's
//! Runs at once, and the children table; then what runs after each set.
//!
//! The sets load on the client, keyed on the run and its live refresh only. The table's filter
//! lives in a signal and refetches the table in place, and opening a child is a client-side
//! navigation, so neither reloads the parent page.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use leptos::prelude::*;
use leptos_router::hooks::use_navigate;
use leptos_router::NavigateOptions;
use orbital::components::{
    AutoGrid, Body1, Caption1, Card, CardContent, CardHeader, CardSectionBorder, EmptyState,
    SpacingSize, StatCard, Subtitle2,
};
use orbital::primitives::{
    Badge, BadgeAppearance, BadgeColor, Button, ButtonAppearance, ColumnType, DataTable,
    DataTableColumnDef, DataTableEmptyView, DataTableErrorView, DataTableEvents,
    DataTableHeaderChromeConfig, DataTableNoResultsView, DataTableSource, DataTableToolbarConfig,
    Flex, FlexAlign, FlexWrap, Label, Link, MessageBar, MessageBarActions, MessageBarBody,
    MessageBarIntent, MessageBarTitle, PageFetcher, PagingMode, ProgressBar, Select, Skeleton,
    SkeletonItem, Timestamp,
};
use orbital_data::{DataRecord, DataValue};
use orbital_paging::{Page, PageRequest};

use crate::components::{ListLoad, ListLoadError, RunStatusBadge};
use crate::server::{list_child_sets, list_set_runs, ChildFilter, ChildRunRow, ChildSetSummary};
use crate::RunStatus;

/// Children per page in a set's table.
const CHILDREN_PAGE_SIZE: u32 = 25;

/// Record key set on a child queued for a slot.
const WAITING_KEY: &str = "waiting";

const fn status_key(status: RunStatus) -> &'static str {
    chronon_backend::run_status_label(status)
}

fn child_to_record(row: ChildRunRow) -> DataRecord {
    let mut fields: HashMap<String, DataValue> = HashMap::from([
        ("child".into(), DataValue::Text(row.label)),
        (
            "result".into(),
            DataValue::Text(status_key(row.result).into()),
        ),
        ("attempts".into(), DataValue::Text(row.attempts.to_string())),
        (
            "started_at".into(),
            DataValue::Text(row.started_at.unwrap_or_default()),
        ),
        (
            "duration".into(),
            DataValue::Text(
                row.duration_ms
                    .map_or_else(|| "\u{2014}".to_string(), chronon_backend::duration_words),
            ),
        ),
        ("ran_with".into(), DataValue::Text(row.ran_with)),
    ]);
    if row.waiting {
        fields.insert(WAITING_KEY.into(), DataValue::Text("waiting".into()));
    }
    DataRecord::new(row.run_id, fields)
}

fn children_columns() -> Vec<DataTableColumnDef> {
    let result_view = Arc::new(|record: DataRecord| {
        if record.get(WAITING_KEY).is_some() {
            return view! {
                <Badge appearance=BadgeAppearance::Tint color=BadgeColor::Subtle>"Waiting for a slot"</Badge>
            }
            .into_any();
        }
        let key = record
            .get("result")
            .map(DataValue::display_string)
            .unwrap_or_default();
        let status = match key.as_str() {
            "running" => RunStatus::Running,
            "completed" => RunStatus::Completed,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            "refused" => RunStatus::Refused,
            _ => RunStatus::Pending,
        };
        view! { <RunStatusBadge status=status /> }.into_any()
    });
    let started_view = Arc::new(|record: DataRecord| {
        let at = record
            .get("started_at")
            .map(DataValue::display_string)
            .unwrap_or_default();
        view! { <span>{(!at.is_empty()).then(|| view! { <Timestamp value=at /> })}</span> }
            .into_any()
    });
    vec![
        DataTableColumnDef::new("child", "Child").with_sortable(false),
        DataTableColumnDef::new("result", "Result")
            .with_col_type(ColumnType::SingleSelect)
            .with_sortable(false)
            .with_cell_view(result_view),
        DataTableColumnDef::new("attempts", "Attempts").with_sortable(false),
        DataTableColumnDef::new("started_at", "Started")
            .with_sortable(false)
            .with_cell_view(started_view),
        DataTableColumnDef::new("duration", "Duration").with_sortable(false),
        DataTableColumnDef::new("ran_with", "Ran with").with_sortable(false),
    ]
}

/// A set's children, one page at a time, narrowed to the filter's current value.
fn children_fetcher(set_id: String, filter: RwSignal<String>) -> PageFetcher {
    Arc::new(move |request: PageRequest| {
        let set_id = set_id.clone();
        let filter = ChildFilter::parse(&filter.get_untracked());
        Box::pin(async move {
            let page = list_set_runs(set_id, filter, request).await?;
            Ok(Page {
                items: page.items.into_iter().map(child_to_record).collect(),
                has_more: page.has_more,
                total_count: page.total_count,
                next_request_offset: page.next_request_offset,
                next_cursor: page.next_cursor,
            })
        }) as Pin<Box<dyn Future<Output = Result<Page<DataRecord>, ServerFnError>> + Send>>
    })
}

/// The table of one set's children with its result filter.
#[component]
fn ChildrenTable(set_id: String, refresh: Signal<u32>) -> impl IntoView {
    let navigate = use_navigate();
    let on_row_click = Callback::new(move |(id,): (String,)| {
        navigate(
            &chronon_backend::chronon_run_path(&id),
            NavigateOptions::default(),
        );
    });
    let filter = RwSignal::new(ChildFilter::All.key().to_string());
    let load = ListLoad::new();
    let source = DataTableSource::Server {
        fetcher: load.wrap(children_fetcher(set_id, filter)),
        page_size: CHILDREN_PAGE_SIZE,
    };
    // A new filter refetches the same table; the table stays mounted.
    let filter_bump = RwSignal::new(0u32);
    Effect::new(move |prev: Option<()>| {
        filter.track();
        if prev.is_some() {
            filter_bump.update(|n| *n = n.wrapping_add(1));
        }
    });
    let table_refresh = Signal::derive(move || {
        refresh
            .get()
            .wrapping_add(filter_bump.get())
            .wrapping_add(load.refresh.get())
    });
    let events = DataTableEvents {
        on_row_click: Some(on_row_click),
        ..Default::default()
    };
    view! {
        <Flex vertical=true gap=SpacingSize::Size120.flex_gap()>
            <Flex align=FlexAlign::Center gap=SpacingSize::Size80.flex_gap()>
                <Label>"Result"</Label>
                <div data-testid="children-filter">
                    <Select bind=filter>
                        {ChildFilter::ALL.into_iter().map(|f| view! {
                            <option value=f.key()>{f.label()}</option>
                        }).collect_view()}
                    </Select>
                </div>
            </Flex>
            <div data-testid="children-table">
                <DataTable
                    data_source=source
                    paging=PagingMode::Paged
                    max_height=520.0
                    columns=children_columns()
                    sortable=false
                    toolbar_config=DataTableToolbarConfig {
                        quick_search: false,
                        filter_panel: false,
                        column_picker: false,
                        pivot: false,
                        export_menu: false,
                    }
                    header_chrome=DataTableHeaderChromeConfig {
                        column_menu: false,
                        column_filter_button: false,
                        column_hide: false,
                        show_table_grid: true,
                    }
                    events=events
                    refresh_signal=table_refresh
                >
                    <DataTableEmptyView slot>
                        <ListLoadError load=load what="children" fallback=ViewFn::from(|| view! {
                            <MessageBar intent=MessageBarIntent::Info>"No children in this set yet."</MessageBar>
                        }) />
                    </DataTableEmptyView>
                    <DataTableNoResultsView slot>
                        <ListLoadError load=load what="children" fallback=ViewFn::from(|| view! {
                            <MessageBar intent=MessageBarIntent::Info>"No children have that result. Pick Any result to see them all."</MessageBar>
                        }) />
                    </DataTableNoResultsView>
                    <DataTableErrorView slot>
                        <ListLoadError load=load what="children" fallback=ViewFn::from(|| ()) />
                    </DataTableErrorView>
                </DataTable>
            </div>
        </Flex>
    }
}

/// One set: progress, counts, the child job's Runs at once, and the children table.
///
/// `set` is the set's latest counts; the card and its table stay mounted while they change.
#[component]
fn ChildSetCard(
    set_id: String,
    set: Memo<Option<ChildSetSummary>>,
    refresh: Signal<u32>,
) -> impl IntoView {
    let read = move |f: fn(&ChildSetSummary) -> String| {
        Signal::derive(move || set.with(|s| s.as_ref().map(f).unwrap_or_default()))
    };
    let name = read(|s| s.child_job_name.clone());
    let progress =
        Signal::derive(move || set.with(|s| s.as_ref().map_or(0.0, ChildSetSummary::progress)));
    let settled_at =
        Signal::derive(move || set.with(|s| s.as_ref().and_then(|s| s.settled_at.clone())));
    let progress_line = read(|s| s.progress_line.clone());
    let slots_line = read(|s| format!("{} Runs at once is part of the job:", s.slots_line));
    let edit_href = read(|s| s.edit_href.clone());
    let done = read(|s| s.done.to_string());
    let running = read(|s| s.running.to_string());
    let waiting = read(|s| s.waiting.to_string());
    let failed = read(|s| s.failed.to_string());
    view! {
        <div data-testid="children-card">
            <Card>
                <CardHeader><Subtitle2>{move || format!("Children: {}", name.get())}</Subtitle2></CardHeader>
                <CardSectionBorder />
                <CardContent>
                    <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                        <div data-testid="children-progress">
                            <ProgressBar value=progress />
                        </div>
                        <Flex align=FlexAlign::Center gap=SpacingSize::Size40.flex_gap() wrap=FlexWrap::Wrap>
                            {move || settled_at.get().map(|at| view! {
                                <Body1>"Settled"</Body1><Timestamp value=at /><Body1>"\u{00b7}"</Body1>
                            })}
                            <span data-testid="children-progress-line"><Body1>{progress_line}</Body1></span>
                        </Flex>
                        <AutoGrid min="140px">
                            <div data-testid="children-done"><StatCard label="Done" value=done /></div>
                            <div data-testid="children-running"><StatCard label="Running" value=running /></div>
                            <div data-testid="children-waiting"><StatCard label="Waiting for a slot" value=waiting /></div>
                            <div data-testid="children-failed"><StatCard label="Failed" value=failed /></div>
                        </AutoGrid>
                        <Flex align=FlexAlign::Center gap=SpacingSize::Size80.flex_gap() wrap=FlexWrap::Wrap>
                            <Caption1>{slots_line}</Caption1>
                            <span data-testid="children-edit-child-job">
                                <Link href=edit_href.get_untracked()>{move || format!("Edit {}", name.get())}</Link>
                            </span>
                        </Flex>
                        <ChildrenTable set_id=set_id refresh=refresh />
                    </Flex>
                </CardContent>
            </Card>
        </div>
    }
}

/// What runs after the sets.
#[component]
fn ThenCard(sets: Vec<ChildSetSummary>) -> impl IntoView {
    let lines: Vec<_> = sets.into_iter().filter_map(|s| s.then).collect();
    (!lines.is_empty()).then(|| {
        view! {
            <div data-testid="then-card">
                <Card>
                    <CardHeader><Subtitle2>"Then"</Subtitle2></CardHeader>
                    <CardSectionBorder />
                    <CardContent>
                        <Flex vertical=true gap=SpacingSize::Size80.flex_gap()>
                            {lines.into_iter().map(|line| {
                                let link = line.run_id.clone().map(|id| view! {
                                    <Link href=chronon_backend::chronon_run_path(&id)>"Open its run"</Link>
                                });
                                view! {
                                    <Flex align=FlexAlign::Center gap=SpacingSize::Size80.flex_gap() wrap=FlexWrap::Wrap>
                                        <Body1>{line.text}</Body1>
                                        {line.started_at.map(|at| view! { <Timestamp value=at /> })}
                                        {link}
                                    </Flex>
                                }
                            }).collect_view()}
                        </Flex>
                    </CardContent>
                </Card>
            </div>
        }
    })
}

/// Skeleton for the Children card while the sets load.
#[component]
fn ChildrenSkeleton() -> impl IntoView {
    view! {
        <div data-testid="children-loading">
            <Card>
                <CardHeader><Subtitle2>"Children"</Subtitle2></CardHeader>
                <CardContent>
                    <Skeleton>
                        <Flex vertical=true gap=SpacingSize::Size120.flex_gap()>
                            <SkeletonItem />
                            <SkeletonItem />
                            <SkeletonItem />
                        </Flex>
                    </Skeleton>
                </CardContent>
            </Card>
        </div>
    }
}

/// The parent run's child sets, the Then card, or the empty and error states.
///
/// Draws nothing for a run whose job no other job names as its parent and that spawned no set.
#[component]
pub fn ChildrenSection(
    /// The parent run.
    run_id: Signal<String>,
    /// True when some job names this run's job as its parent.
    is_parent: Signal<bool>,
    /// Bumped by live events, so counts move without reloading the page.
    refresh: Signal<u32>,
) -> impl IntoView {
    let retry = RwSignal::new(0u32);
    let sets = crate::utils::client_fetch(move || {
        let id = run_id.get();
        let _ = refresh.get();
        let _ = retry.get();
        async move {
            Some(
                list_child_sets(id)
                    .await
                    .map_err(|e| crate::errors::friendly_error(&e)),
            )
        }
    });
    // The tables refetch with the counts.
    let table_refresh = Signal::derive(move || refresh.get().wrapping_add(retry.get()));
    // Cards stay mounted while counts change: keyed on the set ids only.
    let set_ids = Memo::new(move |_| {
        sets.with(|s| match s {
            Some(Ok(list)) => Some(Ok(list
                .iter()
                .map(|s| s.set_id.clone())
                .collect::<Vec<_>>())),
            Some(Err(e)) => Some(Err(e.clone())),
            None => None,
        })
    });

    move || {
        match set_ids.get() {
        None => is_parent.get().then(|| view! { <ChildrenSkeleton /> }.into_any()),
        Some(Err(error)) => Some(view! {
            <div data-testid="children-error">
                <Card>
                    <CardHeader><Subtitle2>"Children"</Subtitle2></CardHeader>
                    <CardContent>
                        <MessageBar intent=MessageBarIntent::Error>
                            <MessageBarBody>
                                <MessageBarTitle>{error.title}</MessageBarTitle>
                                {error.detail}
                            </MessageBarBody>
                            <MessageBarActions>
                                <Button
                                    appearance=ButtonAppearance::Secondary
                                    on_click=Callback::new(move |_| retry.update(|n| *n = n.wrapping_add(1)))
                                >
                                    "Try again"
                                </Button>
                            </MessageBarActions>
                        </MessageBar>
                    </CardContent>
                </Card>
            </div>
        }.into_any()),
        Some(Ok(ids)) if ids.is_empty() => is_parent.get().then(|| view! {
            <div data-testid="children-empty">
                <Card>
                    <CardHeader><Subtitle2>"Children"</Subtitle2></CardHeader>
                    <CardContent>
                        <EmptyState
                            message="No children yet"
                            description="The parent's script hasn't spawned a set. Its children show here when it does."
                        />
                    </CardContent>
                </Card>
            </div>
        }.into_any()),
        Some(Ok(ids)) => Some(view! {
            <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                {ids.into_iter().map(|id| {
                    let id_for_card = id.clone();
                    let current = Memo::new(move |_| {
                        sets.with(|s| match s {
                            Some(Ok(list)) => list.iter().find(|x| x.set_id == id).cloned(),
                            _ => None,
                        })
                    });
                    view! { <ChildSetCard set_id=id_for_card set=current refresh=table_refresh /> }
                }).collect_view()}
                {move || sets.with(|s| match s {
                    Some(Ok(list)) => Some(view! { <ThenCard sets=list.clone() /> }),
                    _ => None,
                })}
            </Flex>
        }.into_any()),
    }
    }
}
