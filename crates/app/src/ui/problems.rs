//! Problems: table with kind filter, Dismiss and a link to the title.

use std::fmt;

use iced::widget::{Space, button, checkbox, column, pick_list, row, scrollable, text};
use iced::{Alignment, Element, Fill};
use mediaorg_api::ProblemKind;

use super::{badge, card, empty, heading};
use crate::app::{App, Message};
use crate::{format, style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KindChoice(Option<ProblemKind>);

impl fmt::Display for KindChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.map_or("All kinds", format::problem_kind))
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.problems_ui;
    let mut choices = vec![KindChoice(None)];
    choices.extend(ProblemKind::ALL.into_iter().map(|k| KindChoice(Some(k))));
    let controls = row![
        pick_list(choices, Some(KindChoice(ui.kind)), |c: KindChoice| {
            Message::ProblemKindFilter(c.0)
        })
        .width(220),
        checkbox(ui.show_dismissed)
            .label("Show dismissed")
            .on_toggle(Message::ShowDismissed),
        Space::new().width(Fill),
        text("Export (CSV/HTML) arrives with reports in phase 5")
            .size(12)
            .style(text::secondary),
    ]
    .spacing(16)
    .align_y(Alignment::Center);

    let body: Element<'_, Message> = match &app.problems {
        None => empty("Loading…"),
        Some(list) => {
            let items: Vec<_> = list
                .items
                .iter()
                .filter(|p| ui.kind.is_none_or(|k| p.kind == k))
                .collect();
            if items.is_empty() {
                empty("No problems of this kind.")
            } else {
                let mut rows = column![].spacing(6);
                for p in items {
                    let mut actions = row![].spacing(6);
                    if let Some(id) = &p.title_id {
                        actions = actions.push(
                            button(text("Show title").size(12))
                                .style(button::secondary)
                                .on_press(Message::OpenTitle(id.clone())),
                        );
                    }
                    if !p.dismissed {
                        actions = actions.push(
                            button(text("Dismiss").size(12))
                                .style(button::text)
                                .on_press(Message::Dismiss(p.id)),
                        );
                    } else {
                        actions = actions.push(text("dismissed").size(12).style(text::secondary));
                    }
                    rows = rows.push(
                        card(
                            row![
                                column![
                                    badge(
                                        format::problem_kind(p.kind),
                                        style::problem_color(p.kind)
                                    ),
                                    text(p.title.clone().unwrap_or_default()).size(14),
                                ]
                                .spacing(4)
                                .width(220),
                                text(&p.detail).size(13).width(Fill),
                                actions,
                            ]
                            .spacing(16)
                            .align_y(Alignment::Center),
                        )
                        .padding(12)
                        .width(Fill),
                    );
                }
                scrollable(rows).height(Fill).into()
            }
        }
    };
    let total = app
        .problems
        .as_ref()
        .map(|p| p.counts.iter().map(|c| c.count).sum::<i64>())
        .unwrap_or(0);
    column![
        row![
            heading("Problems"),
            text(format!("{total} open")).style(text::secondary)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
        controls,
        body
    ]
    .spacing(14)
    .into()
}
