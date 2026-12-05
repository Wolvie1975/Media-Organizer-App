//! Settings: connection, drives, background service, library rules, Plex,
//! open-folder mapping, reports, appearance.

use iced::widget::{
    Space, button, checkbox, column, pick_list, row, scrollable, text, text_input, toggler,
};
use iced::{Alignment, Element, Fill};
use mediaorg_api::DriveRole;

use super::{badge, card, empty, heading, section};
use crate::app::{App, Edit, Message};
use crate::config::ThemeChoice;
use crate::format;

const ROLES: [DriveRole; 3] = [DriveRole::Movies, DriveRole::Tv, DriveRole::Mixed];

fn field<'a>(label: &'a str, input: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![text(label).size(14).width(170), input.into()]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
}

fn hint(s: &str) -> Element<'_, Message> {
    text(s).size(12).style(text::secondary).into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let s = &app.settings;
    let mut col = column![].spacing(16).padding(iced::Padding {
        right: 16.0,
        ..Default::default()
    });

    // Connection (app side).
    col = col.push(
        card(
            column![
                section("Connection"),
                field(
                    "Service address",
                    text_input("http://localhost:8740", &s.server)
                        .on_input(Message::ServerChanged)
                        .padding(6)
                ),
                field(
                    "Token",
                    text_input("token", &s.token)
                        .on_input(Message::TokenChanged)
                        .secure(true)
                        .padding(6)
                ),
                row![
                    button(
                        text(if app.connecting {
                            "Connecting…"
                        } else {
                            "Reconnect"
                        })
                        .size(13)
                    )
                    .on_press_maybe((!app.connecting).then_some(Message::Connect)),
                    hint("Saved in ~/.config/mediaorg/app.toml on this computer."),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            ]
            .spacing(10),
        )
        .width(Fill),
    );

    let Some(draft) = &s.draft else {
        col = col.push(empty("Loading service settings…"));
        return column![heading("Settings"), scrollable(col).height(Fill)]
            .spacing(16)
            .into();
    };

    // Drives.
    let mut drives = column![section("Drives")].spacing(10);
    for (i, d) in draft.drives.iter().enumerate() {
        let live = app.drives.iter().flatten().find(|x| x.label == d.label);
        let state = match live {
            Some(x) if x.mounted => badge("mounted", super::color(0x3fb37f)),
            Some(_) => badge("not mounted", super::color(0xe5534b)),
            None => badge("new", super::color(0x9ca3af)),
        };
        drives = drives.push(
            row![
                text_input("label", &d.label)
                    .on_input(move |v| Message::Edit(Edit::DriveLabel(i, v)))
                    .padding(6)
                    .width(110),
                text_input("/mnt/media1", &d.root)
                    .on_input(move |v| Message::Edit(Edit::DriveRoot(i, v)))
                    .padding(6)
                    .width(Fill),
                pick_list(ROLES, Some(d.role), move |r| Message::Edit(
                    Edit::DriveRole(i, r)
                ))
                .width(110),
                checkbox(d.removable)
                    .label("may be unplugged")
                    .on_toggle(move |b| Message::Edit(Edit::DriveRemovable(i, b))),
                state,
                button(text("Remove").size(12))
                    .style(button::text)
                    .on_press(Message::Edit(Edit::RemoveDrive(i))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        if let Some(u) = &d.uuid {
            drives = drives.push(hint(u.as_str()));
        }
    }
    drives = drives.push(
        row![
            button(text("Detect drives").size(13)).style(button::secondary).on_press(Message::DetectDrives),
            hint("Role: movies or TV drive; a movie on the TV drive (or the reverse) is reported as a problem."),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    if let Some(cands) = &s.candidates {
        if cands.is_empty() {
            drives = drives.push(hint("No media drives found among the mounts (detection only works on the Linux server)."));
        }
        for (i, c) in cands.iter().enumerate() {
            let what = format!(
                "{} · {} · suggested {} · {} videos sampled{}",
                c.root,
                c.fstype,
                format::role(c.suggested_role),
                c.video_files_sampled,
                c.known_label
                    .as_deref()
                    .map(|l| format!(" · already {l}"))
                    .unwrap_or_default()
            );
            let mut r = row![text(what).size(13).width(Fill)]
                .spacing(10)
                .align_y(Alignment::Center);
            if c.known_label.is_none() {
                r = r.push(button(text("Add").size(12)).on_press(Message::AddCandidate(i)));
            }
            drives = drives.push(r);
        }
    }
    col = col.push(card(drives).width(Fill));

    // Background service.
    let st = app.status.as_ref();
    let manual = s.form.full_scan.trim() == "manual";
    let mut service = column![
        section("Background service"),
        field(
            "Status",
            text(match st {
                Some(x) if x.scanning => "scanning".to_string(),
                Some(x) => format!("running, up {}", uptime(x.uptime_secs)),
                None => "not connected".into(),
            })
        ),
        field(
            "Live watching",
            toggler(draft.scan.watch_live).on_toggle(|b| Message::Edit(Edit::WatchLive(b)))
        ),
        field(
            "Daily full scan",
            row![
                checkbox(!manual)
                    .label("at")
                    .on_toggle(|b| Message::Edit(Edit::ManualScan(!b))),
                text_input("03:00", if manual { "" } else { &s.form.full_scan })
                    .on_input_maybe((!manual).then_some(|v| Message::Edit(Edit::FullScan(v))))
                    .padding(6)
                    .width(80),
                hint("local time, HH:MM"),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
    ]
    .spacing(10);
    service = service.push(field(
        "Last scan",
        text(
            st.and_then(|x| x.last_scan.as_deref())
                .map(format::timestamp)
                .unwrap_or_else(|| "never".into()),
        ),
    ));
    service = service.push(field(
        "Keep activity",
        row![
            text_input("90", &s.form.keep_days)
                .on_input(|v| Message::Edit(Edit::KeepDays(v)))
                .padding(6)
                .width(80),
            text("days")
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ));
    service = service.push(
        button(text("Rescan now").size(13))
            .style(button::secondary)
            .on_press(Message::RescanNow),
    );
    col = col.push(card(service).width(Fill));

    // Library rules.
    col = col.push(
        card(
            column![
                section("Library rules"),
                field("Movie folders", text_input("Movies", &s.form.movie_dirs).on_input(|v| Message::Edit(Edit::MovieDirs(v))).padding(6)),
                field("TV folders", text_input("TV Shows", &s.form.tv_dirs).on_input(|v| Message::Edit(Edit::TvDirs(v))).padding(6)),
                field("File types", text_input("mkv, mp4, …", &s.form.extensions).on_input(|v| Message::Edit(Edit::Extensions(v))).padding(6)),
                field("Ignore", text_input("**/Sample/**, …", &s.form.ignore).on_input(|v| Message::Edit(Edit::Ignore(v))).padding(6)),
                hint("Comma-separated. Ignore patterns are globs matched against paths inside each drive."),
            ]
            .spacing(10),
        )
        .width(Fill),
    );

    // Plex.
    col = col.push(
        card(
            column![
                section("Plex"),
                field(
                    "Use Plex",
                    toggler(draft.plex.enabled).on_toggle(|b| Message::Edit(Edit::PlexEnabled(b)))
                ),
                field(
                    "Address",
                    text_input("http://localhost:32400", &draft.plex.url)
                        .on_input(|v| Message::Edit(Edit::PlexUrl(v)))
                        .padding(6)
                ),
                hint("Token, Test connection and Docker path mappings arrive in phase 4."),
            ]
            .spacing(10),
        )
        .width(Fill),
    );

    // Open folder mapping.
    let mut maps = column![
        section("Open folder from another PC"),
        hint("When the app runs on another computer, map server folders to how this computer reaches them, e.g. /mnt/media1 → smb://plexbox/media1."),
    ]
    .spacing(10);
    for (i, m) in draft.open_folder.map.iter().enumerate() {
        maps = maps.push(
            row![
                text_input("/mnt/media1", &m.server)
                    .on_input(move |v| Message::Edit(Edit::MapServer(i, v)))
                    .padding(6),
                text("→"),
                text_input("smb://plexbox/media1", &m.client)
                    .on_input(move |v| Message::Edit(Edit::MapClient(i, v)))
                    .padding(6),
                button(text("Remove").size(12))
                    .style(button::text)
                    .on_press(Message::Edit(Edit::RemoveMap(i))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    maps = maps.push(
        button(text("Add mapping").size(12))
            .style(button::secondary)
            .on_press(Message::Edit(Edit::AddMap)),
    );
    col = col.push(card(maps).width(Fill));

    // Reports.
    col = col.push(
        card(
            column![
                section("Reports"),
                checkbox(draft.reports.weekly_summary)
                    .label("Write a weekly summary on the server")
                    .on_toggle(|b| Message::Edit(Edit::WeeklySummary(b))),
                hint("Exports and the weekly summary arrive in phase 5."),
            ]
            .spacing(10),
        )
        .width(Fill),
    );

    // Appearance (app side, applies immediately).
    let dark = app.config.theme == ThemeChoice::Dark;
    col = col.push(
        card(
            column![
                section("Appearance and about"),
                field(
                    "Dark theme",
                    toggler(dark).on_toggle(|b| Message::SetTheme(if b {
                        ThemeChoice::Dark
                    } else {
                        ThemeChoice::Light
                    }))
                ),
                field(
                    "Version",
                    text(format!(
                        "app {} · service {}",
                        env!("CARGO_PKG_VERSION"),
                        st.map(|x| x.version.as_str()).unwrap_or("?")
                    ))
                ),
            ]
            .spacing(10),
        )
        .width(Fill),
    );

    // Save bar.
    let dirty = s.dirty();
    let mut bar = row![].spacing(12).align_y(Alignment::Center);
    if let Some(n) = &s.note {
        bar = bar.push(text(n).size(13));
    }
    bar = bar.push(Space::new().width(Fill));
    bar = bar.push(
        button(text("Revert").size(13))
            .style(button::text)
            .on_press_maybe(dirty.then_some(Message::RevertSettings)),
    );
    bar = bar.push(
        button(
            text(if s.saving {
                "Saving…"
            } else {
                "Save service settings"
            })
            .size(13),
        )
        .on_press_maybe((dirty && !s.saving).then_some(Message::SaveSettings)),
    );

    column![heading("Settings"), scrollable(col).height(Fill), bar]
        .spacing(12)
        .into()
}

fn uptime(secs: u64) -> String {
    match secs {
        0..=3599 => format!("{} min", secs / 60),
        3600..=86_399 => format!("{} h", secs / 3600),
        _ => format!("{} days", secs / 86_400),
    }
}
