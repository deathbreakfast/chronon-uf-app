use std::sync::Arc;

use leptos::prelude::*;
use leptos_router::components::A;
use orbital::components::Body1Strong;
use orbital::primitives::{Button, ButtonAppearance, ButtonSize, DataTableColumnDef, Flex, Link};
use orbital_data::DataRecord;

fn field(record: &DataRecord, key: &str) -> String {
    record
        .get(key)
        .map(orbital_data::DataValue::display_string)
        .unwrap_or_default()
}

pub fn scripts_table_columns() -> Vec<DataTableColumnDef> {
    // The signature hash sits in the name's tooltip; it's for checking versions, not reading.
    let name_view = Arc::new(|record: DataRecord| {
        let name = field(&record, "name");
        let tooltip = format!("Signature hash {}", field(&record, "signature"));
        view! {
            <span title=tooltip data-testid="scripts-name-cell"><Body1Strong>{name}</Body1Strong></span>
        }
        .into_any()
    });

    let used_by_view = Arc::new(|record: DataRecord| {
        let jobs = field(&record, "used_by");
        let view = if jobs.is_empty() {
            view! { <span>"No jobs yet"</span> }.into_any()
        } else {
            let links = jobs
                .lines()
                .map(|job| {
                    let href = chronon_backend::chronon_job_path(job);
                    let job = job.to_string();
                    view! { <Link href=href>{job}</Link> }
                })
                .collect::<Vec<_>>()
                .into_iter()
                .collect_view();
            view! { <Flex vertical=true>{links}</Flex> }.into_any()
        };
        view! { <div data-testid="scripts-used-by-cell">{view}</div> }.into_any()
    });

    let schedule_view = Arc::new(|record: DataRecord| {
        let href = format!(
            "{}?script={}",
            crate::paths::JOBS_NEW,
            chronon_backend::encode_ops_path_segment(&field(&record, "name"))
        );
        view! {
            <span data-testid="scripts-schedule-it">
                <A href=href>
                    <Button appearance=ButtonAppearance::Subtle size=ButtonSize::Small>"Schedule it"</Button>
                </A>
            </span>
        }
        .into_any()
    });

    vec![
        DataTableColumnDef::new("name", "Script")
            .with_sortable(false)
            .with_cell_view(name_view),
        DataTableColumnDef::new("description", "What it does").with_sortable(false),
        DataTableColumnDef::new("params_summary", "Parameters").with_sortable(false),
        DataTableColumnDef::new("used_by", "Used by")
            .with_sortable(false)
            .with_cell_view(used_by_view),
        DataTableColumnDef::new("schedule_it", "")
            .with_sortable(false)
            .with_cell_view(schedule_view),
    ]
}
