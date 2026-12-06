//! Application state, messages and update logic. Views live in `ui/`.

use std::collections::HashMap;
use std::time::Duration;

use iced::widget::image;
use iced::{Subscription, Task, Theme};
use mediaorg_api::settings::{DriveSetting, FolderMap, PathMap};
use mediaorg_api::{
    ActivityEntry, DriveCandidate, DriveInfo, DriveRole, PathMapSuggestion, PlexStatus,
    PlexTestRequest, PlexTestResult, ProblemKind, ProblemList, ReportFormat, ReportKind, Settings,
    Status, TitleDetail, TitleKind, TitlePage,
};

use crate::client::{Client, Download, Res, TitlesQuery};
use crate::config::{self, AppConfig, ThemeChoice};
use crate::{style, ui};

pub const PER_PAGE: u32 = 60;
const REFRESH: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Overview,
    Library,
    Drives,
    Problems,
    Activity,
    Settings,
}

impl Screen {
    pub const ALL: [Screen; 6] = [
        Screen::Overview,
        Screen::Library,
        Screen::Drives,
        Screen::Problems,
        Screen::Activity,
        Screen::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Screen::Overview => "Overview",
            Screen::Library => "Library",
            Screen::Drives => "Drives",
            Screen::Problems => "Problems",
            Screen::Activity => "Activity",
            Screen::Settings => "Settings",
        }
    }
}

/// Library filter chips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibFilter {
    All,
    Movies,
    Tv,
    Drive(String),
    Problems,
}

#[derive(Debug, Default)]
pub struct Library {
    pub search: String,
    pub filter: Option<LibFilter>,
    pub initial: Option<String>,
    pub page: u32,
    pub result: Option<TitlePage>,
    pub loading: bool,
    seq: u64,
    pub detail: Option<TitleDetail>,
    pub detail_loading: Option<String>,
    pub season: Option<i32>,
    pub selected_file: Option<i64>,
    pub confirm_trash: Option<i64>,
    pub trashing: bool,
}

#[derive(Debug, Default)]
pub struct Overview {
    pub search: String,
    pub quick: Option<TitlePage>,
    seq: u64,
}

#[derive(Debug)]
pub struct Problems {
    pub kind: Option<ProblemKind>,
    pub show_dismissed: bool,
    pub page: u32,
}

impl Default for Problems {
    fn default() -> Self {
        Self {
            kind: None,
            show_dismissed: false,
            page: 1,
        }
    }
}

/// Text fields of the Settings form that are edited as free text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsForm {
    pub movie_dirs: String,
    pub tv_dirs: String,
    pub extensions: String,
    pub ignore: String,
    pub full_scan: String,
    pub keep_days: String,
}

impl SettingsForm {
    fn from(s: &Settings) -> Self {
        Self {
            movie_dirs: s.library.movie_dirs.join(", "),
            tv_dirs: s.library.tv_dirs.join(", "),
            extensions: s.library.extensions.join(", "),
            ignore: s.library.ignore.join(", "),
            full_scan: s.scan.full_scan.clone(),
            keep_days: s.activity.keep_days.to_string(),
        }
    }
}

fn list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Default)]
pub struct SettingsScreen {
    /// As last loaded from or saved to the service.
    pub loaded: Option<Settings>,
    pub draft: Option<Settings>,
    pub form: SettingsForm,
    pub candidates: Option<Vec<DriveCandidate>>,
    pub saving: bool,
    pub note: Option<String>,
    /// Connection fields (app side).
    pub server: String,
    pub token: String,
    pub plex: PlexUi,
}

/// The Plex part of the Settings screen (token and actions go straight to
/// the service, not through the settings draft).
#[derive(Debug, Default)]
pub struct PlexUi {
    pub status: Option<PlexStatus>,
    /// New token being typed; never filled from the service.
    pub token: String,
    pub test: Option<PlexTestResult>,
    pub suggestions: Option<Vec<PathMapSuggestion>>,
    /// "Testing…", "Syncing…" and so on while an action runs.
    pub busy: Option<&'static str>,
    pub note: Option<String>,
}

impl SettingsScreen {
    /// The draft with the free-text fields applied.
    pub fn merged(&self) -> Option<Settings> {
        let mut s = self.draft.clone()?;
        s.library.movie_dirs = list(&self.form.movie_dirs);
        s.library.tv_dirs = list(&self.form.tv_dirs);
        s.library.extensions = list(&self.form.extensions);
        s.library.ignore = list(&self.form.ignore);
        s.scan.full_scan = self.form.full_scan.trim().to_string();
        s.activity.keep_days = self
            .form
            .keep_days
            .trim()
            .parse()
            .unwrap_or(s.activity.keep_days);
        Some(s)
    }

    pub fn dirty(&self) -> bool {
        self.merged() != self.loaded
    }
}

pub struct App {
    pub config: AppConfig,
    pub client: Option<Client>,
    /// First launch: ask for address and token.
    pub setup: bool,
    pub connecting: bool,
    pub screen: Screen,
    pub error: Option<String>,
    pub status: Option<Status>,
    pub drives: Option<Vec<DriveInfo>>,
    /// Drive opened from an Overview card; highlighted on the Drives screen.
    pub drive_focus: Option<String>,
    pub problems: Option<ProblemList>,
    pub activity: Option<Vec<ActivityEntry>>,
    pub overview: Overview,
    pub library: Library,
    pub problems_ui: Problems,
    pub settings: SettingsScreen,
    /// Posters by title id: `None` while loading or when there is none.
    pub posters: HashMap<String, Option<image::Handle>>,
    pub export: ExportState,
}

/// Report export and catalog backup (shown on Problems and Settings).
#[derive(Debug, Default)]
pub struct ExportState {
    pub busy: bool,
    /// Where the last file was saved, or why it failed.
    pub last: Option<Result<String, String>>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Noop,
    Tick,
    Navigate(Screen),
    /// Open the Drives screen with this drive highlighted.
    OpenDrive(String),
    DismissError,
    // connection
    ServerChanged(String),
    TokenChanged(String),
    Connect,
    Connected(Res<Status>),
    // data
    StatusLoaded(Res<Status>),
    DrivesLoaded(Res<Vec<DriveInfo>>),
    ProblemsLoaded(Res<ProblemList>),
    ActivityLoaded(Res<Vec<ActivityEntry>>),
    // overview
    OverviewSearch(String),
    OverviewSubmit,
    QuickLoaded(u64, Res<TitlePage>),
    // library
    LibrarySearch(String),
    LibraryFilter(LibFilter),
    LibraryInitial(Option<String>),
    LibraryPage(u32),
    TitlesLoaded(u64, Res<TitlePage>),
    OpenTitle(String),
    TitleLoaded(Res<TitleDetail>),
    CloseDetail,
    SelectSeason(i32),
    SelectFile(i64),
    CopyPath(String),
    OpenFolder(String),
    RequestTrash(i64),
    CancelTrash,
    ConfirmTrash(String),
    Trashed(Res<()>),
    // problems
    ProblemKindFilter(Option<ProblemKind>),
    ProblemPage(u32),
    ShowDismissed(bool),
    Dismiss(i64),
    Dismissed(Res<()>),
    ShowProblemsOf(ProblemKind),
    // settings
    SettingsLoaded(Res<Settings>),
    Edit(Edit),
    SaveSettings,
    SettingsSaved(Res<Settings>),
    RevertSettings,
    RescanNow,
    ScanRequested(Res<mediaorg_api::ScanStarted>),
    DetectDrives,
    Detected(Res<Vec<DriveCandidate>>),
    AddCandidate(usize),
    SetTheme(ThemeChoice),
    // posters and Plex
    PosterLoaded(String, Res<Option<image::Handle>>),
    PlexStatusLoaded(Res<PlexStatus>),
    PlexTokenChanged(String),
    SavePlexToken,
    PlexTokenSaved(Res<()>),
    TestPlex,
    PlexTested(Res<PlexTestResult>),
    SyncPlex,
    PlexSynced(Res<PlexStatus>),
    SuggestPathMaps,
    PathMapsSuggested(Res<Vec<PathMapSuggestion>>),
    UseSuggestion(usize),
    // reports and backup
    Export(ReportKind, ReportFormat, Option<ProblemKind>),
    BackupCatalog,
    Saved(Res<String>),
    OpenPath(String),
}

/// Edits to the settings draft.
#[derive(Debug, Clone)]
pub enum Edit {
    DriveLabel(usize, String),
    DriveRoot(usize, String),
    DriveRole(usize, DriveRole),
    DriveRemovable(usize, bool),
    RemoveDrive(usize),
    MovieDirs(String),
    TvDirs(String),
    Extensions(String),
    Ignore(String),
    WatchLive(bool),
    FullScan(String),
    ManualScan(bool),
    KeepDays(String),
    PlexEnabled(bool),
    PlexUrl(String),
    PathMapContainer(usize, String),
    PathMapHost(usize, String),
    AddPathMap,
    RemovePathMap(usize),
    WeeklySummary(bool),
    MapServer(usize, String),
    MapClient(usize, String),
    AddMap,
    RemoveMap(usize),
}

impl App {
    pub fn boot() -> (Self, Task<Message>) {
        let saved = config::load();
        let setup = saved.is_none();
        let config = saved.unwrap_or_default();
        let client = (!setup).then(|| Client::new(&config.server, &config.token));
        let mut app = App {
            settings: SettingsScreen {
                server: config.server.clone(),
                token: config.token.clone(),
                ..Default::default()
            },
            config,
            client,
            setup,
            connecting: false,
            screen: Screen::Overview,
            error: None,
            status: None,
            drives: None,
            drive_focus: None,
            problems: None,
            activity: None,
            overview: Overview::default(),
            library: Library {
                page: 1,
                ..Default::default()
            },
            problems_ui: Problems::default(),
            posters: HashMap::new(),
            export: ExportState::default(),
        };
        // Development aid: open a given screen (and title) at launch, e.g.
        // MEDIAORG_START=library:m-alien-1979
        let mut start_title = None;
        if let Ok(start) = std::env::var("MEDIAORG_START") {
            let (screen, title) = start.split_once(':').unwrap_or((&start, ""));
            if let Some(s) = Screen::ALL
                .into_iter()
                .find(|s| s.label().eq_ignore_ascii_case(screen))
            {
                app.screen = s;
            }
            start_title = Some(title.to_string()).filter(|t| !t.is_empty());
        }
        let mut tasks = Vec::new();
        if !app.setup {
            tasks.push(app.refresh());
            tasks.push(app.load_settings());
            if let (Some(id), Some(c)) = (start_title, app.client()) {
                tasks.push(Task::perform(c.title(id), Message::TitleLoaded));
            }
        }
        (app, Task::batch(tasks))
    }

    pub fn title(&self) -> String {
        "Media Organizer".into()
    }

    pub fn theme(&self) -> Theme {
        match self.config.theme {
            ThemeChoice::Dark => style::dark_theme(),
            ThemeChoice::Light => Theme::Light,
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.client.is_some() && !self.setup {
            iced::time::every(REFRESH).map(|_| Message::Tick)
        } else {
            Subscription::none()
        }
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        ui::view(self)
    }

    fn client(&self) -> Option<Client> {
        self.client.clone()
    }

    fn load_settings(&self) -> Task<Message> {
        match self.client() {
            Some(c) => Task::perform(c.settings(), Message::SettingsLoaded),
            None => Task::none(),
        }
    }

    pub fn titles_query(&self) -> TitlesQuery {
        let l = &self.library;
        let mut q = TitlesQuery {
            q: Some(l.search.trim().to_string()).filter(|s| !s.is_empty()),
            initial: l.initial.clone(),
            page: l.page.max(1),
            per_page: PER_PAGE,
            ..Default::default()
        };
        match &l.filter {
            None | Some(LibFilter::All) => {}
            Some(LibFilter::Movies) => q.kind = Some(TitleKind::Movie),
            Some(LibFilter::Tv) => q.kind = Some(TitleKind::Show),
            Some(LibFilter::Drive(d)) => q.drive = Some(d.clone()),
            Some(LibFilter::Problems) => q.problems = true,
        }
        q
    }

    fn load_titles(&mut self) -> Task<Message> {
        let Some(c) = self.client() else {
            return Task::none();
        };
        self.library.seq += 1;
        self.library.loading = true;
        let seq = self.library.seq;
        Task::perform(c.titles(self.titles_query()), move |r| {
            Message::TitlesLoaded(seq, r)
        })
    }

    fn load_problems(&self) -> Task<Message> {
        match self.client() {
            Some(c) => Task::perform(
                c.problems(None, self.problems_ui.show_dismissed),
                Message::ProblemsLoaded,
            ),
            None => Task::none(),
        }
    }

    /// Reload what the current screen shows.
    fn refresh(&mut self) -> Task<Message> {
        let Some(c) = self.client() else {
            return Task::none();
        };
        let mut tasks = vec![Task::perform(c.clone().status(), Message::StatusLoaded)];
        match self.screen {
            Screen::Overview => {
                tasks.push(Task::perform(c.clone().drives(), Message::DrivesLoaded));
                tasks.push(self.load_problems());
            }
            Screen::Library => {
                tasks.push(Task::perform(c.clone().drives(), Message::DrivesLoaded));
                tasks.push(self.load_titles());
            }
            Screen::Drives => {
                tasks.push(Task::perform(c.clone().drives(), Message::DrivesLoaded));
                tasks.push(self.load_problems());
                tasks.push(Task::perform(
                    c.clone().activity(10),
                    Message::ActivityLoaded,
                ));
            }
            Screen::Problems => tasks.push(self.load_problems()),
            Screen::Activity => tasks.push(Task::perform(
                c.clone().activity(300),
                Message::ActivityLoaded,
            )),
            Screen::Settings => {
                tasks.push(Task::perform(c.clone().drives(), Message::DrivesLoaded));
                tasks.push(Task::perform(
                    c.clone().plex_status(),
                    Message::PlexStatusLoaded,
                ));
            }
        }
        Task::batch(tasks)
    }

    fn plex_on(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.plex.is_some())
    }

    /// Request posters not asked for yet (Plex on only).
    fn load_posters<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) -> Task<Message> {
        let Some(c) = self.client().filter(|_| self.plex_on()) else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        for id in ids {
            if self.posters.contains_key(id) {
                continue;
            }
            self.posters.insert(id.clone(), None);
            let key = id.clone();
            tasks.push(Task::perform(c.clone().poster(id.clone()), move |r| {
                Message::PosterLoaded(key, r.map(|b| b.map(image::Handle::from_bytes)))
            }));
        }
        Task::batch(tasks)
    }

    fn fail(&mut self, e: String) {
        self.error = Some(e);
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => Task::none(),
            Message::Tick => self.refresh(),
            Message::Navigate(screen) => {
                self.screen = screen;
                self.drive_focus = None;
                let mut t = vec![self.refresh()];
                if screen == Screen::Settings && !self.settings.dirty() {
                    t.push(self.load_settings());
                }
                Task::batch(t)
            }
            Message::OpenDrive(label) => {
                let task = self.update(Message::Navigate(Screen::Drives));
                self.drive_focus = Some(label);
                task
            }
            Message::DismissError => {
                self.error = None;
                Task::none()
            }

            // ----- connection -----
            Message::ServerChanged(s) => {
                self.settings.server = s;
                Task::none()
            }
            Message::TokenChanged(t) => {
                self.settings.token = t;
                Task::none()
            }
            Message::Connect => {
                let c = Client::new(self.settings.server.trim(), self.settings.token.trim());
                self.connecting = true;
                Task::perform(c.status(), Message::Connected)
            }
            Message::Connected(r) => {
                self.connecting = false;
                match r {
                    Ok(status) => {
                        self.config.server = self.settings.server.trim().to_string();
                        self.config.token = self.settings.token.trim().to_string();
                        if let Err(e) = config::save(&self.config) {
                            self.fail(format!("connected, but could not save the app config: {e}"));
                        } else {
                            self.error = None;
                        }
                        self.client = Some(Client::new(&self.config.server, &self.config.token));
                        self.status = Some(status);
                        self.setup = false;
                        self.library.result = None;
                        Task::batch([self.refresh(), self.load_settings()])
                    }
                    Err(e) => {
                        self.fail(e);
                        Task::none()
                    }
                }
            }

            // ----- data -----
            Message::StatusLoaded(r) => {
                match r {
                    Ok(s) => {
                        let synced = |st: Option<&Status>| {
                            st.and_then(|x| x.plex.as_ref())
                                .and_then(|p| p.last_sync.clone())
                        };
                        if synced(self.status.as_ref()) != synced(Some(&s)) {
                            // A Plex sync finished: posters that were missing may exist now.
                            self.posters.retain(|_, p| p.is_some());
                        }
                        self.status = Some(s);
                        if self
                            .error
                            .as_deref()
                            .is_some_and(|e| e.starts_with("cannot reach"))
                        {
                            self.error = None;
                        }
                    }
                    Err(e) => {
                        self.status = None;
                        self.fail(e);
                    }
                }
                // The title list may have arrived before the status said Plex is on.
                let ids: Vec<String> = self
                    .library
                    .result
                    .iter()
                    .flat_map(|p| p.items.iter().map(|t| t.title_id.clone()))
                    .collect();
                self.load_posters(&ids)
            }
            Message::DrivesLoaded(r) => {
                match r {
                    Ok(d) => self.drives = Some(d),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ProblemsLoaded(r) => {
                match r {
                    Ok(p) => self.problems = Some(p),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ActivityLoaded(r) => {
                match r {
                    Ok(a) => self.activity = Some(a),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }

            // ----- overview -----
            Message::OverviewSearch(s) => {
                self.overview.search = s;
                let q = self.overview.search.trim().to_string();
                if q.is_empty() {
                    self.overview.quick = None;
                    return Task::none();
                }
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.overview.seq += 1;
                let seq = self.overview.seq;
                let query = TitlesQuery {
                    q: Some(q),
                    page: 1,
                    per_page: 8,
                    ..Default::default()
                };
                Task::perform(c.titles(query), move |r| Message::QuickLoaded(seq, r))
            }
            Message::QuickLoaded(seq, r) => {
                if seq == self.overview.seq {
                    match r {
                        Ok(p) => self.overview.quick = Some(p),
                        Err(e) => self.fail(e),
                    }
                }
                Task::none()
            }
            Message::OverviewSubmit => {
                self.library.search = self.overview.search.clone();
                self.library.filter = None;
                self.library.page = 1;
                self.update(Message::Navigate(Screen::Library))
            }

            // ----- library -----
            Message::LibrarySearch(s) => {
                self.library.search = s;
                self.library.page = 1;
                self.load_titles()
            }
            Message::LibraryFilter(f) => {
                self.library.filter = if f == LibFilter::All { None } else { Some(f) };
                self.library.page = 1;
                self.load_titles()
            }
            Message::LibraryInitial(init) => {
                self.library.initial = init;
                self.library.page = 1;
                self.load_titles()
            }
            Message::LibraryPage(p) => {
                self.library.page = p.max(1);
                self.load_titles()
            }
            Message::TitlesLoaded(seq, r) => {
                if seq == self.library.seq {
                    self.library.loading = false;
                    match r {
                        Ok(p) => {
                            let ids: Vec<String> =
                                p.items.iter().map(|t| t.title_id.clone()).collect();
                            self.library.result = Some(p);
                            return self.load_posters(&ids);
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Task::none()
            }
            Message::OpenTitle(id) => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                if self.screen != Screen::Library {
                    self.screen = Screen::Library;
                    if self.library.result.is_none() {
                        let t = self.load_titles();
                        self.library.detail_loading = Some(id.clone());
                        return Task::batch([t, Task::perform(c.title(id), Message::TitleLoaded)]);
                    }
                }
                self.library.detail_loading = Some(id.clone());
                Task::perform(c.title(id), Message::TitleLoaded)
            }
            Message::TitleLoaded(r) => {
                self.library.detail_loading = None;
                match r {
                    Ok(d) => {
                        let same = self.library.detail.as_ref().map(|x| &x.summary.title_id)
                            == Some(&d.summary.title_id);
                        if !same {
                            self.library.season = d.seasons.first().map(|s| s.season);
                            self.library.selected_file = d.files.first().map(|f| f.id);
                            self.library.confirm_trash = None;
                        }
                        self.library.detail = Some(d);
                    }
                    Err(e) => self.fail(e),
                }
                match &self.library.detail {
                    Some(d) if d.has_poster => {
                        let id = d.summary.title_id.clone();
                        self.load_posters([&id])
                    }
                    _ => Task::none(),
                }
            }
            Message::CloseDetail => {
                self.library.detail = None;
                self.library.confirm_trash = None;
                Task::none()
            }
            Message::SelectSeason(s) => {
                self.library.season = Some(s);
                self.library.confirm_trash = None;
                if let Some(d) = &self.library.detail {
                    self.library.selected_file =
                        d.files.iter().find(|f| f.season == Some(s)).map(|f| f.id);
                }
                Task::none()
            }
            Message::SelectFile(id) => {
                self.library.selected_file = Some(id);
                self.library.confirm_trash = None;
                Task::none()
            }
            Message::CopyPath(p) => iced::clipboard::write(p),
            Message::OpenFolder(path) => {
                if let Some(target) = self.folder_target(&path)
                    && let Err(e) = open_in_file_manager(&target)
                {
                    self.fail(e);
                }
                Task::none()
            }
            Message::RequestTrash(id) => {
                self.library.confirm_trash = Some(id);
                Task::none()
            }
            Message::CancelTrash => {
                self.library.confirm_trash = None;
                Task::none()
            }
            Message::ConfirmTrash(path) => {
                let Some(target) = self.file_target(&path) else {
                    self.library.confirm_trash = None;
                    return Task::none();
                };
                self.library.trashing = true;
                Task::perform(async move { trash_file(&target) }, Message::Trashed)
            }
            Message::Trashed(r) => {
                self.library.trashing = false;
                self.library.confirm_trash = None;
                if let Err(e) = r {
                    self.fail(e);
                    return Task::none();
                }
                let mut t = vec![self.load_problems(), self.load_titles()];
                if let Some(c) = self.client() {
                    t.push(Task::perform(c.clone().status(), Message::StatusLoaded));
                    if let Some(d) = &self.library.detail {
                        t.push(Task::perform(
                            c.title(d.summary.title_id.clone()),
                            Message::TitleLoaded,
                        ));
                    }
                }
                Task::batch(t)
            }

            // ----- problems -----
            Message::ProblemKindFilter(k) => {
                self.problems_ui.kind = k;
                self.problems_ui.page = 1;
                Task::none()
            }
            Message::ProblemPage(p) => {
                self.problems_ui.page = p.max(1);
                Task::none()
            }
            Message::ShowDismissed(b) => {
                self.problems_ui.show_dismissed = b;
                self.problems_ui.page = 1;
                self.load_problems()
            }
            Message::ShowProblemsOf(k) => {
                self.problems_ui.kind = Some(k);
                self.problems_ui.page = 1;
                self.update(Message::Navigate(Screen::Problems))
            }
            Message::Dismiss(id) => match self.client() {
                Some(c) => Task::perform(c.dismiss(id), Message::Dismissed),
                None => Task::none(),
            },
            Message::Dismissed(r) => {
                if let Err(e) = r {
                    self.fail(e);
                }
                let mut t = vec![self.load_problems()];
                if let (Some(c), Some(d)) = (self.client(), &self.library.detail) {
                    t.push(Task::perform(
                        c.title(d.summary.title_id.clone()),
                        Message::TitleLoaded,
                    ));
                }
                Task::batch(t)
            }

            // ----- settings -----
            Message::SettingsLoaded(r) => {
                match r {
                    Ok(s) => {
                        self.settings.form = SettingsForm::from(&s);
                        self.settings.draft = Some(s.clone());
                        self.settings.loaded = Some(s);
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::Edit(e) => {
                self.apply_edit(e);
                Task::none()
            }
            Message::RevertSettings => {
                if let Some(s) = self.settings.loaded.clone() {
                    self.settings.form = SettingsForm::from(&s);
                    self.settings.draft = Some(s);
                }
                self.settings.note = None;
                Task::none()
            }
            Message::SaveSettings => {
                let (Some(c), Some(s)) = (self.client(), self.settings.merged()) else {
                    return Task::none();
                };
                if let Err(e) = s.validate() {
                    self.settings.note = Some(e);
                    return Task::none();
                }
                self.settings.saving = true;
                self.settings.note = None;
                Task::perform(c.save_settings(s), Message::SettingsSaved)
            }
            Message::SettingsSaved(r) => {
                self.settings.saving = false;
                match r {
                    Ok(s) => {
                        self.settings.form = SettingsForm::from(&s);
                        self.settings.draft = Some(s.clone());
                        self.settings.loaded = Some(s);
                        self.settings.note =
                            Some("Saved. The service is rescanning with the new settings.".into());
                    }
                    Err(e) => self.settings.note = Some(format!("Not saved: {e}")),
                }
                self.refresh()
            }
            Message::RescanNow => match self.client() {
                Some(c) => Task::perform(c.scan(), Message::ScanRequested),
                None => Task::none(),
            },
            Message::ScanRequested(r) => {
                match r {
                    Ok(s) => {
                        self.settings.note = Some(
                            if s.started {
                                "Full scan started."
                            } else {
                                "A scan is already running."
                            }
                            .into(),
                        )
                    }
                    Err(e) => self.fail(e),
                }
                self.refresh()
            }
            Message::DetectDrives => match self.client() {
                Some(c) => Task::perform(c.detect(), Message::Detected),
                None => Task::none(),
            },
            Message::Detected(r) => {
                match r {
                    Ok(c) => self.settings.candidates = Some(c),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::AddCandidate(i) => {
                let cand = self
                    .settings
                    .candidates
                    .as_ref()
                    .and_then(|c| c.get(i))
                    .cloned();
                if let (Some(c), Some(draft)) = (cand, self.settings.draft.as_mut()) {
                    let mut n = draft.drives.len() + 1;
                    while draft.drives.iter().any(|d| d.label == format!("drive{n}")) {
                        n += 1;
                    }
                    draft.drives.push(DriveSetting {
                        label: format!("drive{n}"),
                        root: c.root.clone(),
                        uuid: c.uuid.clone(),
                        role: c.suggested_role,
                        removable: c.root.starts_with("/run/media/"),
                    });
                    if let Some(list) = self.settings.candidates.as_mut() {
                        list.remove(i);
                    }
                }
                Task::none()
            }
            Message::SetTheme(t) => {
                self.config.theme = t;
                if let Err(e) = config::save(&self.config) {
                    self.fail(e);
                }
                Task::none()
            }

            // ----- posters and Plex -----
            Message::PosterLoaded(id, r) => {
                // A failed poster is shown as initials; no error banner.
                self.posters.insert(id, r.ok().flatten());
                Task::none()
            }
            Message::PlexStatusLoaded(r) => {
                if let Ok(s) = r {
                    self.settings.plex.status = Some(s);
                }
                Task::none()
            }
            Message::PlexTokenChanged(t) => {
                self.settings.plex.token = t;
                Task::none()
            }
            Message::SavePlexToken => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.settings.plex.busy = Some("Saving token…");
                let token = self.settings.plex.token.trim().to_string();
                Task::perform(c.plex_token(token), Message::PlexTokenSaved)
            }
            Message::PlexTokenSaved(r) => {
                let p = &mut self.settings.plex;
                p.busy = None;
                p.note = Some(match r {
                    Ok(()) if p.token.trim().is_empty() => "Plex token cleared.".into(),
                    Ok(()) => "Plex token saved on the server.".into(),
                    Err(e) => format!("Token not saved: {e}"),
                });
                p.token.clear();
                match self.client() {
                    Some(c) => Task::perform(c.plex_status(), Message::PlexStatusLoaded),
                    None => Task::none(),
                }
            }
            Message::TestPlex => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                let p = &mut self.settings.plex;
                p.busy = Some("Testing…");
                p.note = None;
                let req = PlexTestRequest {
                    url: self.settings.draft.as_ref().map(|d| d.plex.url.clone()),
                    token: Some(p.token.trim().to_string()).filter(|t| !t.is_empty()),
                };
                Task::perform(c.plex_test(req), Message::PlexTested)
            }
            Message::PlexTested(r) => {
                let p = &mut self.settings.plex;
                p.busy = None;
                match r {
                    Ok(t) => p.test = Some(t),
                    Err(e) => p.note = Some(e),
                }
                Task::none()
            }
            Message::SyncPlex => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.settings.plex.busy = Some("Syncing…");
                self.settings.plex.note = None;
                Task::perform(c.plex_sync(), Message::PlexSynced)
            }
            Message::PlexSynced(r) => {
                let p = &mut self.settings.plex;
                p.busy = None;
                match r {
                    Ok(s) => {
                        p.note = Some(match &s.error {
                            Some(e) => format!("Sync failed: {e}"),
                            None => format!("Synced {} items and {} files.", s.items, s.parts),
                        });
                        p.status = Some(s);
                        // Posters may have appeared; ask again.
                        self.posters.retain(|_, p| p.is_some());
                    }
                    Err(e) => p.note = Some(format!("Sync failed: {e}")),
                }
                self.refresh()
            }
            Message::SuggestPathMaps => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.settings.plex.busy = Some("Looking…");
                Task::perform(c.plex_suggest(), Message::PathMapsSuggested)
            }
            Message::PathMapsSuggested(r) => {
                let p = &mut self.settings.plex;
                p.busy = None;
                match r {
                    Ok(s) => {
                        if s.is_empty() {
                            p.note = Some(
                                "No suggestion: sync with Plex first, and make sure the drives have been scanned."
                                    .into(),
                            );
                        }
                        p.suggestions = Some(s);
                    }
                    Err(e) => p.note = Some(e),
                }
                Task::none()
            }
            Message::UseSuggestion(i) => {
                let sugg = self
                    .settings
                    .plex
                    .suggestions
                    .as_ref()
                    .and_then(|s| s.get(i))
                    .cloned();
                if let (Some(s), Some(d)) = (sugg, self.settings.draft.as_mut()) {
                    use_suggestion(&mut d.plex.path_map, &s);
                    self.settings.note =
                        Some("Mapping added. Save service settings to apply it.".into());
                }
                Task::none()
            }

            // ----- reports and backup -----
            Message::Export(kind, format, problem_kind) => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.export = ExportState {
                    busy: true,
                    last: None,
                };
                Task::perform(
                    async move { save_download(c.report(kind, format, problem_kind).await?) },
                    Message::Saved,
                )
            }
            Message::BackupCatalog => {
                let Some(c) = self.client() else {
                    return Task::none();
                };
                self.export = ExportState {
                    busy: true,
                    last: None,
                };
                Task::perform(
                    async move { save_download(c.backup().await?) },
                    Message::Saved,
                )
            }
            Message::Saved(r) => {
                self.export = ExportState {
                    busy: false,
                    last: Some(r),
                };
                Task::none()
            }
            Message::OpenPath(p) => {
                if let Err(e) = open_in_file_manager(&p) {
                    self.fail(e);
                }
                Task::none()
            }
        }
    }

    fn apply_edit(&mut self, e: Edit) {
        let form = &mut self.settings.form;
        match e {
            Edit::MovieDirs(s) => return form.movie_dirs = s,
            Edit::TvDirs(s) => return form.tv_dirs = s,
            Edit::Extensions(s) => return form.extensions = s,
            Edit::Ignore(s) => return form.ignore = s,
            Edit::FullScan(s) => return form.full_scan = s,
            Edit::KeepDays(s) => {
                return form.keep_days = s.chars().filter(char::is_ascii_digit).collect();
            }
            Edit::ManualScan(manual) => {
                form.full_scan = if manual {
                    "manual".into()
                } else {
                    "03:00".into()
                };
                return;
            }
            _ => {}
        }
        let Some(d) = self.settings.draft.as_mut() else {
            return;
        };
        match e {
            Edit::DriveLabel(i, s) => {
                if let Some(x) = d.drives.get_mut(i) {
                    x.label = s;
                }
            }
            Edit::DriveRoot(i, s) => {
                if let Some(x) = d.drives.get_mut(i) {
                    x.root = s;
                }
            }
            Edit::DriveRole(i, r) => {
                if let Some(x) = d.drives.get_mut(i) {
                    x.role = r;
                }
            }
            Edit::DriveRemovable(i, b) => {
                if let Some(x) = d.drives.get_mut(i) {
                    x.removable = b;
                }
            }
            Edit::RemoveDrive(i) if i < d.drives.len() => {
                d.drives.remove(i);
            }
            Edit::WatchLive(b) => d.scan.watch_live = b,
            Edit::PlexEnabled(b) => d.plex.enabled = b,
            Edit::PlexUrl(s) => d.plex.url = s,
            Edit::PathMapContainer(i, s) => {
                if let Some(m) = d.plex.path_map.get_mut(i) {
                    m.container = s;
                }
            }
            Edit::PathMapHost(i, s) => {
                if let Some(m) = d.plex.path_map.get_mut(i) {
                    m.host = s;
                }
            }
            Edit::AddPathMap => d.plex.path_map.push(PathMap {
                container: String::new(),
                host: String::new(),
            }),
            Edit::RemovePathMap(i) if i < d.plex.path_map.len() => {
                d.plex.path_map.remove(i);
            }
            Edit::WeeklySummary(b) => d.reports.weekly_summary = b,
            Edit::MapServer(i, s) => {
                if let Some(m) = d.open_folder.map.get_mut(i) {
                    m.server = s;
                }
            }
            Edit::MapClient(i, s) => {
                if let Some(m) = d.open_folder.map.get_mut(i) {
                    m.client = s;
                }
            }
            Edit::AddMap => d.open_folder.map.push(FolderMap {
                server: String::new(),
                client: String::new(),
            }),
            Edit::RemoveMap(i) if i < d.open_folder.map.len() => {
                d.open_folder.map.remove(i);
            }
            _ => {}
        }
    }

    /// What "Open folder" opens for a file: its folder when the service is
    /// on this machine, else the folder through a path mapping; `None` hides
    /// the button.
    pub fn folder_target(&self, abs_path: &str) -> Option<String> {
        self.resolve_local_path(crate::format::parent(abs_path))
    }

    pub fn file_target(&self, abs_path: &str) -> Option<String> {
        self.resolve_local_path(abs_path)
    }

    fn resolve_local_path(&self, path: &str) -> Option<String> {
        if self.client.as_ref().is_some_and(Client::is_local) {
            return Some(path.to_string());
        }
        let maps = &self.settings.loaded.as_ref()?.open_folder.map;
        maps.iter()
            .filter(|m| !m.server.is_empty() && path.starts_with(&m.server))
            .max_by_key(|m| m.server.len())
            .map(|m| {
                let rest = &path[m.server.len()..];
                format!("{}{}", m.client.trim_end_matches('/'), rest)
            })
    }
}

/// Add a suggested mapping, replacing one for the same container folder.
fn use_suggestion(maps: &mut Vec<PathMap>, s: &PathMapSuggestion) {
    let same = |m: &PathMap| m.container.trim_end_matches('/') == s.container;
    match maps.iter_mut().find(|m| same(m)) {
        Some(m) => m.host = s.host.clone(),
        None => maps.push(PathMap {
            container: s.container.clone(),
            host: s.host.clone(),
        }),
    }
}

/// Folder downloads are saved to: the user's Downloads folder, else home.
fn download_dir() -> std::path::PathBuf {
    directories::UserDirs::new()
        .and_then(|u| {
            u.download_dir()
                .map(std::path::Path::to_path_buf)
                .or_else(|| Some(u.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| ".".into())
}

/// `name`, or `name (2).ext`, … if it exists.
fn free_name(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

/// Save a download and return where it went.
fn save_download(d: Download) -> Res<String> {
    let dir = download_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = free_name(&dir, &d.name);
    std::fs::write(&path, &d.bytes).map_err(|e| format!("cannot save {}: {e}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

fn open_in_file_manager(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let cmd = ("explorer", target.replace('/', "\\"));
    #[cfg(target_os = "macos")]
    let cmd = ("open", target.to_string());
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let cmd = ("xdg-open", target.to_string());
    std::process::Command::new(cmd.0)
        .arg(&cmd.1)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not open {target}: {e}"))
}

/// Move a local file to the desktop Trash / Recycle Bin.
fn trash_file(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let out = {
        let p = target.replace('/', "\\").replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; \
             [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{p}', \
             'OnlyErrorDialogs', 'SendToRecycleBin')"
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
    };
    #[cfg(target_os = "macos")]
    let out = {
        let escaped = target.replace('\\', "\\\\").replace('"', "\\\"");
        std::process::Command::new("osascript")
            .args([
                "-e",
                &format!("tell application \"Finder\" to delete POSIX file \"{escaped}\""),
            ])
            .output()
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let out = std::process::Command::new("gio")
        .args(["trash", target])
        .output();

    let out = out.map_err(|e| format!("could not trash {target}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("could not trash {target} (exit {})", out.status)
        } else {
            format!("could not trash {target}: {err}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mediaorg_api::settings::FolderMap;

    fn app(server: &str) -> App {
        let config = AppConfig {
            server: server.into(),
            token: "t".into(),
            theme: ThemeChoice::Dark,
        };
        App {
            client: Some(Client::new(server, "t")),
            settings: SettingsScreen::default(),
            config,
            setup: false,
            connecting: false,
            screen: Screen::Overview,
            error: None,
            status: None,
            drives: None,
            drive_focus: None,
            problems: None,
            activity: None,
            overview: Overview::default(),
            library: Library {
                page: 1,
                ..Default::default()
            },
            problems_ui: Problems::default(),
            posters: HashMap::new(),
            export: ExportState::default(),
        }
    }

    fn loaded(a: &mut App, s: Settings) {
        let _ = a.update(Message::SettingsLoaded(Ok(s)));
    }

    #[test]
    fn drive_card_opens_drives_with_focus() {
        let mut a = app("http://localhost:8740");
        let _ = a.update(Message::OpenDrive("drive2".into()));
        assert_eq!(a.screen, Screen::Drives);
        assert_eq!(a.drive_focus.as_deref(), Some("drive2"));
        // Arriving from the sidebar shows no highlight.
        let _ = a.update(Message::Navigate(Screen::Overview));
        let _ = a.update(Message::Navigate(Screen::Drives));
        assert_eq!(a.drive_focus, None);
    }

    #[test]
    fn free_names_do_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_name(dir.path(), "a.csv"), dir.path().join("a.csv"));
        std::fs::write(dir.path().join("a.csv"), "x").unwrap();
        assert_eq!(free_name(dir.path(), "a.csv"), dir.path().join("a (2).csv"));
        std::fs::write(dir.path().join("a (2).csv"), "x").unwrap();
        assert_eq!(free_name(dir.path(), "a.csv"), dir.path().join("a (3).csv"));
    }

    #[test]
    fn suggestion_adds_or_replaces_a_mapping() {
        let mut a = app("http://localhost:8740");
        let mut s = Settings::default();
        s.plex.path_map.push(PathMap {
            container: "/data/movies/".into(),
            host: "/mnt/old".into(),
        });
        loaded(&mut a, s);
        let sugg = |c: &str, h: &str| PathMapSuggestion {
            container: c.into(),
            host: h.into(),
            matched: 9,
            sampled: 10,
            already_set: false,
        };
        a.settings.plex.suggestions = Some(vec![
            sugg("/data/movies", "/mnt/media1/Movies"),
            sugg("/data/tv", "/mnt/media2/TV Shows"),
        ]);
        let _ = a.update(Message::UseSuggestion(0));
        let _ = a.update(Message::UseSuggestion(1));
        let maps = &a.settings.draft.as_ref().unwrap().plex.path_map;
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[0].host, "/mnt/media1/Movies");
        assert_eq!(maps[1].container, "/data/tv");
        assert!(a.settings.dirty());
    }

    #[test]
    fn settings_edits_mark_dirty_and_merge() {
        let mut a = app("http://localhost:8740");
        let mut s = Settings::default();
        s.drives.push(DriveSetting {
            label: "drive1".into(),
            root: "/mnt/media1".into(),
            uuid: None,
            role: DriveRole::Mixed,
            removable: false,
        });
        loaded(&mut a, s);
        assert!(!a.settings.dirty());

        let _ = a.update(Message::Edit(Edit::DriveRole(0, DriveRole::Movies)));
        let _ = a.update(Message::Edit(Edit::MovieDirs("Movies,  Films ,".into())));
        let _ = a.update(Message::Edit(Edit::KeepDays("3x0".into())));
        let _ = a.update(Message::Edit(Edit::ManualScan(true)));
        assert!(a.settings.dirty());
        let m = a.settings.merged().unwrap();
        assert_eq!(m.drives[0].role, DriveRole::Movies);
        assert_eq!(m.library.movie_dirs, ["Movies", "Films"]);
        assert_eq!(m.activity.keep_days, 30);
        assert_eq!(m.scan.full_scan, "manual");
        assert!(m.validate().is_ok());

        let _ = a.update(Message::RevertSettings);
        assert!(!a.settings.dirty());
    }

    #[test]
    fn library_query_follows_filters() {
        let mut a = app("http://localhost:8740");
        a.library.search = "  alien ".into();
        a.library.filter = Some(LibFilter::Drive("drive2".into()));
        a.library.page = 3;
        let q = a.titles_query();
        assert_eq!(q.q.as_deref(), Some("alien"));
        assert_eq!(q.drive.as_deref(), Some("drive2"));
        assert_eq!((q.page, q.per_page, q.problems), (3, PER_PAGE, false));
        a.library.filter = Some(LibFilter::Tv);
        assert_eq!(a.titles_query().kind, Some(TitleKind::Show));
    }

    #[test]
    fn open_folder_target() {
        let path = "/mnt/media1/Movies/Alien (1979)/Alien (1979).mkv";
        // On the server: the folder itself.
        assert_eq!(
            app("http://localhost:8740").folder_target(path).as_deref(),
            Some("/mnt/media1/Movies/Alien (1979)")
        );

        // On another PC: hidden without a mapping, mapped with one.
        let mut remote = app("http://plexbox:8740");
        assert_eq!(remote.folder_target(path), None);
        let mut s = Settings::default();
        s.open_folder.map = vec![
            FolderMap {
                server: "/mnt".into(),
                client: "smb://plexbox/mnt".into(),
            },
            FolderMap {
                server: "/mnt/media1".into(),
                client: "smb://plexbox/media1/".into(),
            },
        ];
        loaded(&mut remote, s);
        assert_eq!(
            remote.folder_target(path).as_deref(),
            Some("smb://plexbox/media1/Movies/Alien (1979)")
        );
    }

    #[test]
    fn stale_title_results_are_ignored() {
        let mut a = app("http://localhost:8740");
        a.library.seq = 5;
        let page = |total| TitlePage {
            total,
            page: 1,
            per_page: PER_PAGE,
            items: vec![],
        };
        let _ = a.update(Message::TitlesLoaded(4, Ok(page(1))));
        assert!(a.library.result.is_none());
        let _ = a.update(Message::TitlesLoaded(5, Ok(page(2))));
        assert_eq!(a.library.result.as_ref().unwrap().total, 2);
    }
}
