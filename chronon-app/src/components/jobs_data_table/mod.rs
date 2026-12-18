mod columns;
mod fetcher;
mod mapper;

use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::{use_navigate, use_query_map};
use leptos_router::NavigateOptions;
use orbital::components::{EmptyState, EmptyStateCallToAction, MessageBar, MessageBarIntent};
use orbital::primitives::{Button, ButtonAppearance, Flex, FlexAlign, Label, Select};
use orbital::primitives::{
    DataTable, DataTableEmptyView, DataTableErrorView, DataTableEvents, DataTableFeatures,
    DataTableHeaderChromeConfig, DataTableNoResultsView, DataTableSource, DataTableToolbarConfig,
    DataTableToolbarEnd, PagingMode,
};
use turf::inline_style_sheet_values;

use crate::components::{ListLoad, ListLoadError};
use crate::server::JobsShow;
use columns::jobs_table_columns;
use fetcher::{build_jobs_fetcher, JOBS_TABLE_PAGE_SIZE};

/// The `?show=` order and the Show select's value. Changing the select writes `?show=`;
/// changing `?show=` refetches the table in place, so it stays mounted.
fn use_jobs_show(
    load: ListLoad,
    navigate: impl Fn(&str, NavigateOptions) + Clone + 'static,
) -> (Memo<JobsShow>, RwSignal<String>) {
    let query = use_query_map();
    let show =
        Memo::new(move |_| JobsShow::from_query(&query.read().get("show").unwrap_or_default()));
    Effect::new(move |previous: Option<JobsShow>| {
        let now = show.get();
        if previous.is_some_and(|p| p != now) {
            load.retry();
        }
        now
    });
    let picked = RwSignal::new(show.get_untracked().query_value().to_string());
    Effect::new(move |previous: Option<String>| {
        let value = picked.get();
        if previous.is_some_and(|p| p != value) {
            let href = if value.is_empty() {
                crate::paths::JOBS.to_string()
            } else {
                format!("{}?show={value}", crate::paths::JOBS)
            };
            navigate(
                &href,
                NavigateOptions {
                    replace: true,
                    scroll: false,
                    ..NavigateOptions::default()
                },
            );
        }
        value
    });
    (show, picked)
}

/// Show: Yours first, Only yours or Everyone's, on the table's search row.
#[component]
fn JobsShowSelect(picked: RwSignal<String>) -> impl IntoView {
    view! {
        <Flex align=FlexAlign::Center gap=orbital::components::SpacingSize::Size80.flex_gap()>
            <Label>"Show"</Label>
            <div data-testid="jobs-show-select">
                <Select bind=picked>
                    {JobsShow::ALL.into_iter().map(|s| view! {
                        <option value=s.query_value()>{s.label()}</option>
                    }).collect_view()}
                </Select>
            </div>
        </Flex>
    }
}

/// Jobs list DataTable with search, filters, and table layout.
#[component]
pub fn JobsDataTable(
    /// Whether the empty state offers Create job.
    #[prop(into)]
    can_create: Signal<bool>,
) -> impl IntoView {
    let navigate = use_navigate();
    let load = ListLoad::new();
    let (show, picked) = use_jobs_show(load, navigate.clone());

    let on_row_click = Callback::new(move |(id,): (String,)| {
        navigate(
            &chronon_backend::chronon_job_path(&id),
            NavigateOptions::default(),
        );
    });

    let data_source = DataTableSource::Server {
        fetcher: load.wrap(build_jobs_fetcher(show.into())),
        page_size: JOBS_TABLE_PAGE_SIZE,
    };

    let (style_sheet, class_names) = inline_style_sheet_values! {
        .JobsTableSection {
            width: 100%;
        }
    };

    view! {
        <style>{style_sheet}</style>
        <div class=class_names.jobs_table_section id="chronon-jobs-data-table" data-testid="chronon-jobs-data-table">
            <DataTable
                data_source=data_source
                paging=PagingMode::Paged
                flex=true
                features=DataTableFeatures::MULTI_FILTER
                columns=jobs_table_columns()
                sortable=false
                toolbar_config=DataTableToolbarConfig {
                    quick_search: true,
                    filter_panel: true,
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
                refresh_signal=Signal::from(load.refresh)
                events=DataTableEvents {
                    on_row_click: Some(on_row_click),
                    ..Default::default()
                }
            >
                <DataTableToolbarEnd slot>
                    <JobsShowSelect picked=picked />
                </DataTableToolbarEnd>
                <DataTableEmptyView slot>
                    <ListLoadError load=load what="jobs" fallback=ViewFn::from(move || view! {
                    <div data-testid="jobs-empty-state">
                        <EmptyState
                            message=if show.get_untracked() == JobsShow::OnlyYours { "None of your teams own a job yet" } else { "No jobs yet" }
                            description="A job runs one of the site's scripts on a schedule, once at a set time, or only when someone uses Run now. Create one, or look at the scripts it can run."
                            icon=icondata::AiClockCircleOutlined
                        >
                            <EmptyStateCallToAction slot:call_to_action>
                                <Flex gap=orbital::components::SpacingSize::Size120.flex_gap()>
                                    <Show when=move || can_create.get()>
                                        <A href=crate::paths::JOBS_NEW>
                                            <Button appearance=ButtonAppearance::Primary>"Create job"</Button>
                                        </A>
                                    </Show>
                                    <A href=crate::paths::SCRIPTS>
                                        <Button appearance=ButtonAppearance::Secondary>"See the scripts"</Button>
                                    </A>
                                </Flex>
                            </EmptyStateCallToAction>
                        </EmptyState>
                    </div>
                    }) />
                </DataTableEmptyView>
                <DataTableNoResultsView slot>
                    <ListLoadError load=load what="jobs" fallback=ViewFn::from(|| view! {
                        <MessageBar intent=MessageBarIntent::Info>
                            "No jobs match your search or filters. Clear them to see every job."
                        </MessageBar>
                    }) />
                </DataTableNoResultsView>
                <DataTableErrorView slot>
                    <ListLoadError load=load what="jobs" fallback=ViewFn::from(|| ()) />
                </DataTableErrorView>
            </DataTable>
        </div>
    }
}
