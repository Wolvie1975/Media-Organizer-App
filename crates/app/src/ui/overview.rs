//! Overview: search, drive cards, quick results, problem counts, last scan.

use iced::widget::{Space, button, column, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill};

use super::{badge, card, drive_badge, empty, heading, section, usage_bar};
use crate::app::{App, Message};
use crate::{format, style};

pub fn view(app: &App) -> Element<'_, Message> {
    let search = text_input("Find a movie or show…", &app.overview.search)
        .on_input(Message::OverviewSearch)
        .on_submit(Message::OverviewSubmit)
        .padding(10)
        .size(16);

    let mut left = column![search].spacing(16).width(Fill);
    if let Some(q) = &app.overview.quick {
        left = left.push(quick_results(q));
    }
    left = left.push(section("Drives"));
    match &app.drives {
        Some(drives) if !drives.is_empty() => {
            let mut cards = row![].spacing(16);
            for d in drives {
                let state = if d.mounted {
                    ""
                } else if d.removable {
                    " · offline (may be unplugged)"
                } else {
                    " · not mounted"
                };
                cards = cards.push(
                    button(
                        column![
                            row![
                                text(&d.label).size(18),
                                Space::new().width(Fill),
                                badge(format::role(d.role), super::color(0x9ca3af))
                            ]
                            .align_y(Alignment::Center),
                            text(format!("{}{state}", d.root))
                                .size(12)
                                .style(text::secondary),
                            usage_bar(d.total_bytes, d.free_bytes),
                            text(format!(
                                "{} · {} · {}",
                                format::count(d.movie_count, "movie"),
                                format::count(d.show_count, "show"),
                                format::count(d.file_count, "file")
                            ))
                            .size(13),
                        ]
                        .spacing(8),
                    )
                    .padding(16)
                    .width(Fill)
                    .style(style::card_button)
                    .on_press(Message::OpenDrive(d.label.clone())),
                );
            }
            left = left.push(cards);
        }
        Some(_) => left = left.push(empty("No drives yet. Add them in Settings → Drives.")),
        None => left = left.push(empty("Loading…")),
    }

    let mut right = column![section("Problems")].spacing(8).width(300);
    match &app.problems {
        Some(p) if p.counts.is_empty() => {
            right = right.push(text("No problems found.").style(text::secondary))
        }
        Some(p) => {
            for c in &p.counts {
                right = right.push(
                    button(
                        row![
                            badge(format::problem_kind(c.kind), style::problem_color(c.kind)),
                            Space::new().width(Fill),
                            text(c.count.to_string())
                        ]
                        .align_y(Alignment::Center),
                    )
                    .width(Fill)
                    .padding([6, 8])
                    .style(style::row_button(false))
                    .on_press(Message::ShowProblemsOf(c.kind)),
                );
            }
        }
        None => {}
    }
    if let Some(s) = &app.status {
        right = right.push(Space::new().height(12)).push(section("Library"));
        right = right.push(text(format!(
            "{}, {}",
            format::count(s.movie_count, "movie"),
            format::count(s.show_count, "show")
        )));
        right = right.push(
            text(format!("{} files catalogued", s.file_count))
                .size(13)
                .style(text::secondary),
        );
        let last = s
            .last_scan
            .as_deref()
            .map(|t| format!("Last full scan {}", format::ago(t)))
            .unwrap_or("Not scanned yet".into());
        right = right.push(text(last).size(13).style(text::secondary));
    }

    column![
        heading("Overview"),
        scrollable(row![left, right].spacing(24)).height(Fill)
    ]
    .spacing(16)
    .into()
}

fn quick_results(page: &mediaorg_api::TitlePage) -> Element<'_, Message> {
    if page.items.is_empty() {
        return text("No matches.").style(text::secondary).into();
    }
    let mut list = column![].spacing(2);
    for t in &page.items {
        let year = t.year.map(|y| format!(" ({y})")).unwrap_or_default();
        list = list.push(
            button(
                row![
                    text(format!("{}{year}", t.title)).width(Fill),
                    text(if t.season_count > 0 {
                        format!("{} seasons", t.season_count)
                    } else {
                        String::new()
                    })
                    .size(12)
                    .style(text::secondary),
                    drive_badge(&t.drive_badge),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([6, 10])
            .style(style::row_button(false))
            .on_press(Message::OpenTitle(t.title_id.clone())),
        );
    }
    if page.total > page.items.len() as i64 {
        list = list.push(
            button(text(format!("See all {} results in Library", page.total)).size(13))
                .style(iced::widget::button::text)
                .on_press(Message::OverviewSubmit),
        );
    }
    card(list).width(Fill).into()
}
