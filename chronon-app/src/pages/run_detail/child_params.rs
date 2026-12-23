//! A child run's parameters with where each value came from, and the run values behind them.

use leptos::prelude::*;
use orbital::components::{
    Caption1, Card, CardContent, CardHeader, CardSectionBorder, SpacingSize, Subtitle2,
};
use orbital::primitives::{
    Accordion, AccordionHeader, AccordionItem, Code, Flex, Table, TableBody, TableCell,
    TableHeader, TableHeaderCell, TableRow,
};

use crate::server::ParamRow;

/// Parameters card: each parameter, the run value it came from (or Fixed), and the value the
/// child got; its run values in a closed Accordion under the table.
#[component]
pub fn ChildParamsCard(
    /// Each parameter with its source.
    rows: Vec<ParamRow>,
    /// The run's values as dotted names and text.
    run_values: Vec<(String, String)>,
) -> impl IntoView {
    view! {
        <div data-testid="child-params">
            <Card>
                <CardHeader><Subtitle2>"Parameters"</Subtitle2></CardHeader>
                <CardSectionBorder />
                <CardContent>
                    <Flex vertical=true gap=SpacingSize::Size120.flex_gap()>
                        <Table>
                            <TableHeader>
                                <TableRow>
                                    <TableHeaderCell>"Parameter"</TableHeaderCell>
                                    <TableHeaderCell>"From"</TableHeaderCell>
                                    <TableHeaderCell>"Value"</TableHeaderCell>
                                </TableRow>
                            </TableHeader>
                            <TableBody>
                                {rows.into_iter().map(|row| {
                                    let testid = format!("child-param-{}", row.name);
                                    view! {
                                    <TableRow attr:data-testid=testid>
                                        <TableCell>{row.name}</TableCell>
                                        <TableCell>
                                            {row.from.map_or_else(
                                                || "Fixed".into_any(),
                                                |name| view! { <Code text=name /> }.into_any(),
                                            )}
                                        </TableCell>
                                        <TableCell>{row.value}</TableCell>
                                    </TableRow>
                                    }
                                }).collect_view()}
                            </TableBody>
                        </Table>
                        <Caption1>"Resolved when the child was created and kept for every retry."</Caption1>
                        <div data-testid="child-run-values">
                            <Accordion collapsible=true>
                                <AccordionItem value="run-values">
                                    <AccordionHeader slot>"Run values"</AccordionHeader>
                                    <Table>
                                        <TableBody>
                                            {run_values.into_iter().map(|(name, value)| view! {
                                                <TableRow>
                                                    <TableCell><Code text=name /></TableCell>
                                                    <TableCell>{value}</TableCell>
                                                </TableRow>
                                            }).collect_view()}
                                        </TableBody>
                                    </Table>
                                </AccordionItem>
                            </Accordion>
                        </div>
                    </Flex>
                </CardContent>
            </Card>
        </div>
    }
}

/// Outputs card: what the run published with `set_output`.
#[component]
pub fn OutputsCard(
    /// `(key, value)` pairs.
    outputs: Vec<(String, String)>,
) -> impl IntoView {
    view! {
        <div data-testid="run-outputs">
            <Card>
                <CardHeader><Subtitle2>"Outputs"</Subtitle2></CardHeader>
                <CardSectionBorder />
                <CardContent>
                    <Flex vertical=true gap=SpacingSize::Size120.flex_gap()>
                        <Table>
                            <TableHeader>
                                <TableRow>
                                    <TableHeaderCell>"Key"</TableHeaderCell>
                                    <TableHeaderCell>"Value"</TableHeaderCell>
                                </TableRow>
                            </TableHeader>
                            <TableBody>
                                {outputs.into_iter().map(|(key, value)| view! {
                                    <TableRow>
                                        <TableCell><Code text=key /></TableCell>
                                        <TableCell>{value}</TableCell>
                                    </TableRow>
                                }).collect_view()}
                            </TableBody>
                        </Table>
                        <Caption1>"Published by the run. Children read them as parent.output.<key>."</Caption1>
                    </Flex>
                </CardContent>
            </Card>
        </div>
    }
}
