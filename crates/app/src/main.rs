//! `mediaorg`: the Media Organizer desktop app. Reads everything through
//! the `mediaorgd` HTTP API; never touches the drives or the catalog.

mod app;
mod client;
mod config;
mod format;
mod style;
mod ui;

use app::App;

fn main() -> iced::Result {
    iced::application(App::boot, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window_size((1320.0, 860.0))
        .centered()
        .run()
}
