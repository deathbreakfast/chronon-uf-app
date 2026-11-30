/// Loads data on the client only and keeps the latest result in a signal.
///
/// `fetch` runs inside an Effect, so it reruns when a signal it reads (before its `async`
/// block) changes. Effects never run on the server, so server rendering and hydration both
/// see `None` and the page never waits on this data.
pub fn client_fetch<T, Fut>(
    fetch: impl Fn() -> Fut + 'static,
) -> leptos::prelude::RwSignal<Option<T>>
where
    T: Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<T>> + 'static,
{
    use leptos::prelude::{Effect, RwSignal, Set};
    let out = RwSignal::new(None);
    Effect::new(move |_| {
        let fut = fetch();
        leptos::task::spawn_local_scoped(async move {
            if let Some(value) = fut.await {
                out.set(Some(value));
            }
        });
    });
    out
}
