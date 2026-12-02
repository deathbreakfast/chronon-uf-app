use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use leptos::prelude::*;
use orbital::primitives::PageFetcher;
use orbital_data::DataRecord;
use orbital_paging::{Page, PageRequest};

use crate::server::{get_jobs_page, JobsShow, JOBS_PAGE_SIZE};

use super::mapper::job_to_record;

pub const JOBS_TABLE_PAGE_SIZE: u32 = JOBS_PAGE_SIZE;

/// Fetches jobs pages in the order `show` asks for when each page loads.
pub fn build_jobs_fetcher(show: Signal<JobsShow>) -> PageFetcher {
    Arc::new(move |request: PageRequest| {
        let show = show.get_untracked();
        Box::pin(async move {
            let page = get_jobs_page(request, show).await?;
            Ok(Page {
                items: page.items.into_iter().map(job_to_record).collect(),
                has_more: page.has_more,
                total_count: page.total_count,
                next_request_offset: page.next_request_offset,
                next_cursor: page.next_cursor,
            })
        }) as Pin<Box<dyn Future<Output = Result<Page<DataRecord>, ServerFnError>> + Send>>
    })
}
