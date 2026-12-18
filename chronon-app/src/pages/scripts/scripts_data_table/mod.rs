mod columns;
mod fetcher;
mod mapper;

use leptos::prelude::*;
use orbital::components::MessageBar;
use orbital::primitives::{
    DataTable, DataTableEmptyView, DataTableErrorView, DataTableFeatures,
    DataTableHeaderChromeConfig, DataTableNoResultsView, DataTableSource, DataTableToolbarConfig,
    MessageBarIntent, PagingMode,
};

use crate::components::{ListLoad, ListLoadError};
use columns::scripts_table_columns;
use fetcher::{build_scripts_fetcher, SCRIPTS_TABLE_PAGE_SIZE};

/// Scripts registry DataTable with list view.
#[component]
pub fn ScriptsDataTable(
    /// When true, the table grows to fill a flex parent.
    #[prop(default = false)]
    fill_height: bool,
) -> impl IntoView {
    let load = ListLoad::new();
    let data_source = DataTableSource::Server {
        fetcher: load.wrap(build_scripts_fetcher()),
        page_size: SCRIPTS_TABLE_PAGE_SIZE,
    };

    view! {
        <div id="chronon-scripts-data-table" data-testid="chronon-scripts-data-table">
            <DataTable
                data_source=data_source
                paging=PagingMode::Paged
                flex=fill_height
                // Rows, not list cards: the Used by links and Schedule it are cell views.
                features=DataTableFeatures::MULTI_FILTER
                columns=scripts_table_columns()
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
            >
                <DataTableEmptyView slot>
                    <ListLoadError load=load what="scripts" fallback=ViewFn::from(|| view! {
                        <MessageBar intent=MessageBarIntent::Info>
                            "No scripts yet. A developer registers one in the site's code with #[chronon_coordinator_macros::script], and it shows up here ready to schedule."
                        </MessageBar>
                    }) />
                </DataTableEmptyView>
                <DataTableNoResultsView slot>
                    <ListLoadError load=load what="scripts" fallback=ViewFn::from(|| view! {
                        <MessageBar intent=MessageBarIntent::Info>
                            "No scripts match your search or filters. Clear them to see every script."
                        </MessageBar>
                    }) />
                </DataTableNoResultsView>
                <DataTableErrorView slot>
                    <ListLoadError load=load what="scripts" fallback=ViewFn::from(|| ()) />
                </DataTableErrorView>
            </DataTable>
        </div>
    }
}
