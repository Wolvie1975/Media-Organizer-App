//! Activity: chronological log from the service.

use iced::widget::{column, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::{badge, empty, heading};
use crate::app::{App, Message};
use crate::format;

pub fn view(app: &App) -> Element<'_, Message> {
    let body: Element<'_, Message> = match &app.activity {
        None => empty("Loading…"),
        Some(a) if a.is_empty() => empty("No activity yet."),
        Some(entries) => {
            let mut list = column![].spacing(6);
            for e in entries {
                let c = match e.kind.as_str() {
                    "error" => super::color(0xe5534b),
                    "drive" => super::color(0x4fc3d9),
                    "files" => super::color(0x3fb37f),
                    "problems" => super::color(0xe0a43a),
                    _ => super::color(0x9ca3af),
                };
                list = list.push(
                    row![
                        text(format::timestamp(&e.at))
                            .size(12)
                            .style(text::secondary)
                            .width(130),
                        column![badge(e.kind.as_str(), c)].width(90),
                        text(&e.message).size(13).width(Fill),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
            scrollable(list).height(Fill).into()
        }
    };
    column![heading("Activity"), body].spacing(16).into()
}
