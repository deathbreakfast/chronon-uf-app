use std::sync::Arc;

use leptos::prelude::*;
use orbital::primitives::{
    Badge, BadgeAppearance, BadgeColor, ColumnType, DataTableColumnDef, Timestamp,
};
use orbital_data::DataRecord;

use crate::components::RunStatusBadge;
use crate::RunStatus;

use super::mapper::WAITING_FOR_SLOT_KEY;

pub fn runs_table_columns(show_job_column: bool) -> Vec<DataTableColumnDef> {
    let result_view = Arc::new(|record: DataRecord| {
        // Still Queued in the store, but held back by the job's Runs at once.
        if record.get(WAITING_FOR_SLOT_KEY).is_some() {
            return view! {
                <span data-testid="run-waiting-for-slot">
                    <Badge appearance=BadgeAppearance::Tint color=BadgeColor::Subtle>
                        "Waiting for a slot"
                    </Badge>
                </span>
            }
            .into_any();
        }
        let label = record
            .get("result")
            .map(orbital_data::DataValue::display_string)
            .unwrap_or_default();
        let status = match label.as_str() {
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
            .map(orbital_data::DataValue::display_string)
            .unwrap_or_default();
        view! {
            <span data-testid="runs-started-cell">
                {(!at.is_empty()).then(|| view! { <Timestamp value=at /> })}
            </span>
        }
        .into_any()
    });

    let mut cols = Vec::new();
    if show_job_column {
        cols.push(DataTableColumnDef::new("job_name", "Job").with_sortable(false));
    }
    cols.push(
        DataTableColumnDef::new("result", "Result")
            .with_col_type(ColumnType::SingleSelect)
            .with_sortable(false)
            .with_cell_view(result_view),
    );
    cols.push(DataTableColumnDef::new("attempts", "Attempts").with_sortable(false));
    cols.push(
        DataTableColumnDef::new("started_at", "Started")
            .with_sortable(false)
            .with_cell_view(started_view),
    );
    cols.push(DataTableColumnDef::new("duration", "Duration").with_sortable(false));
    cols.push(DataTableColumnDef::new("started_by", "Started by").with_sortable(false));
    cols
}
