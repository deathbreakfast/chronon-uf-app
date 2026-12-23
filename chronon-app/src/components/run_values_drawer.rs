//! The Run values drawer: every run value a parameter can use, by namespace, with what it
//! means and what child 7 of the parent's last set would get.

use std::collections::HashSet;

use leptos::prelude::*;
use orbital::components::{Caption1, SpacingSize};
use orbital::primitives::{
    Accordion, AccordionHeader, AccordionItem, Button, ButtonAppearance, Code, DrawerBody,
    DrawerHeader, DrawerHeaderTitle, DrawerPosition, DrawerSize, Flex, OverlayDrawer, Table,
    TableBody, TableCell, TableHeader, TableHeaderCell, TableRow,
};

use crate::server::ParentRunSample;

/// The drawer. Picking a name hands it to `on_pick`, which binds the parameter in focus.
#[component]
pub fn RunValuesDrawer(
    /// Open state.
    open: RwSignal<bool>,
    /// The parent's last run, for the example column.
    #[prop(into)]
    sample: Signal<Option<ParentRunSample>>,
    /// Called with the picked run value name.
    on_pick: Callback<String>,
) -> impl IntoView {
    let groups = chronon_backend::run_value_groups();
    // Every namespace starts open but The tree, as in the reference.
    let open_items = RwSignal::new(
        groups
            .iter()
            .filter(|g| g.title != "The tree")
            .map(|g| g.title.clone())
            .collect::<HashSet<_>>(),
    );
    let examples = Memo::new(move |_| {
        sample
            .get()
            .map(|s| chronon_backend::preview_child_values(&s))
            .unwrap_or_default()
    });

    view! {
        <OverlayDrawer open=open position=DrawerPosition::Right size=DrawerSize::Medium close_on_esc=true>
            <div data-testid="run-values-drawer">
                <DrawerHeader>
                    <DrawerHeaderTitle>"Run values"</DrawerHeaderTitle>
                </DrawerHeader>
                <DrawerBody>
                    <Flex vertical=true gap=SpacingSize::Size160.flex_gap()>
                        <Caption1>
                            "Write a value as {child.index}. On its own it keeps its type; inside other text it becomes text."
                        </Caption1>
                        <Accordion open_items=open_items multiple=true collapsible=true>
                            {groups.into_iter().map(|group| {
                                let title = group.title.clone();
                                view! {
                                    <AccordionItem value=title.clone()>
                                        <AccordionHeader slot>{title.clone()}</AccordionHeader>
                                        <Table>
                                            <TableHeader>
                                                <TableRow>
                                                    <TableHeaderCell>"Name"</TableHeaderCell>
                                                    <TableHeaderCell>"Example"</TableHeaderCell>
                                                </TableRow>
                                            </TableHeader>
                                            <TableBody>
                                                {group.names.into_iter().map(|(name, meaning)| {
                                                    let pickable = !name.contains('<') && name != "run.started_at";
                                                    let pick_name = name.clone();
                                                    let example_name = name.clone();
                                                    let example = move || {
                                                        chronon_backend::preview_value(&examples.get(), &example_name)
                                                            .unwrap_or_else(|| "\u{2014}".to_string())
                                                    };
                                                    let label = view! { <Code text=name.clone() /> };
                                                    view! {
                                                        <TableRow attr:data-testid=format!("run-value-{name}")>
                                                            <TableCell>
                                                                <Flex vertical=true gap=SpacingSize::Size40.flex_gap()>
                                                                    {if pickable {
                                                                        view! {
                                                                            <Button
                                                                                appearance=ButtonAppearance::Subtle
                                                                                on_click=Callback::new(move |_| {
                                                                                    on_pick.run(pick_name.clone());
                                                                                    open.set(false);
                                                                                })
                                                                            >
                                                                                {label}
                                                                            </Button>
                                                                        }.into_any()
                                                                    } else {
                                                                        label.into_any()
                                                                    }}
                                                                    <Caption1>{meaning}</Caption1>
                                                                </Flex>
                                                            </TableCell>
                                                            <TableCell>{example}</TableCell>
                                                        </TableRow>
                                                    }
                                                }).collect_view()}
                                            </TableBody>
                                        </Table>
                                    </AccordionItem>
                                }
                            }).collect_view()}
                        </Accordion>
                        <Caption1>
                            "There's no slot number: which slot a child lands in changes on retry. Slice work by child.index and child.count instead."
                        </Caption1>
                    </Flex>
                </DrawerBody>
            </div>
        </OverlayDrawer>
    }
}
