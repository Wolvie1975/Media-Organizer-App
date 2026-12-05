# Media Organizer v1: Build Spec

As of 2026-12-05 · Repo: [Wolvie1975/Media-Organizer-App](https://github.com/Wolvie1975/Media-Organizer-App) · Screen designs: [Media Organizer concepts](https://claude.ai/artifact/KH8Tufp1VrhNbtBPxbZaoG) (row "Desktop app: four screens")

## 1. Summary

Media Organizer is a native Rust desktop app, backed by a Rust background service, that shows where every movie and TV episode lives across the two drives of a Fedora 45 Plex server. It also flags duplicates, shows split across drives, missing episodes and names Plex may misread, and can fix them safely after a preview.

**v1 is done when** the owner can open the app, find any title and see its drive and folder in seconds, see what fills each drive, review a list of problems, and safely reunite a split show or remove a duplicate with a preview and an undo log.

### Environment

- **Server:** Fedora 45, Plex Media Server, two data drives (mount points to confirm, e.g. `/mnt/media1`, `/mnt/media2`).
- **Content:** mostly movies and TV. Video `mkv mp4 m4v avi mov wmv ts m2ts webm mpg mpeg`; subtitles `srt ass ssa sub idx vtt`.
- **Where the app runs:** on the server's desktop, or on another Linux PC on the home network. Both talk to the same service.

### Not in v1

Music and photo libraries; Windows/macOS builds; editing Plex's database; downloading metadata from the internet (posters come from Plex only); remote access from outside the home network; multiple users.

## 2. Architecture

Two programs share one Rust workspace:

1. **`mediaorgd` (service)** runs on the server under systemd. It owns the SQLite catalog, watches the drives, runs scheduled full scans, talks to Plex, performs approved file moves, and serves a small HTTP JSON API on the LAN.
2. **`mediaorg` (desktop app)** is a GUI client. It reads everything through the service's API and never touches the drives or the catalog directly.

```
 Desktop app  ──HTTP/JSON + token──▶  mediaorgd  ──▶  SQLite catalog
 (server or LAN PC)                      │
                                         ├──▶  /mnt/media1, /mnt/media2  (inotify + scans)
                                         └──▶  Plex local API (localhost:32400)
```

### Workspace layout

```
media-organizer-app/
  Cargo.toml              # [workspace]
  crates/
    core/                 # models, file name parser, catalog (SQLite), checks
    api/                  # shared request/response types (serde)
    service/              # mediaorgd binary: watcher, scheduler, HTTP API, Plex, mover
    app/                  # mediaorg GUI binary
  packaging/
    mediaorgd.service     # systemd unit
    media-organizer.desktop
  docs/BUILD_SPEC.md
```

### Suggested crates (use latest stable versions at build time)

| Purpose | Crate |
| --- | --- |
| GUI | `iced` (pure Rust; recommended). Alternative: `slint`. See open questions. |
| HTTP server (service) | `axum` + `tokio` |
| HTTP client (app, Plex) | `reqwest` |
| Database | `rusqlite` (`bundled`) with `r2d2` or a single writer task |
| File watching | `notify` (inotify on Linux) |
| Directory walking | `walkdir` or `jwalk` |
| Scheduling | `tokio` interval + `chrono` (simple daily time), or `tokio-cron-scheduler` |
| Parsing | `regex` |
| Config | `serde` + `toml`, paths via `directories` |
| Hashing | `blake3` |
| Logging | `tracing` + `tracing-subscriber` (journald-friendly) |
| Errors | `anyhow` (bins), `thiserror` (libs) |

## 3. Service (`mediaorgd`)

### Config: `/etc/mediaorg/config.toml`

```toml
[api]
listen = "0.0.0.0:8740"           # LAN only; firewall the port to the local subnet
token  = "generated-on-install"

[[drive]]
label = "drive1"
root  = "/mnt/media1"
removable = false

[[drive]]
label = "drive2"
root  = "/mnt/media2"
removable = false

[library]
movie_dirs = ["Movies"]
tv_dirs    = ["TV Shows"]
extensions = ["mkv","mp4","m4v","avi","mov","wmv","ts","m2ts","webm","mpg","mpeg","srt","ass","ssa","sub","idx","vtt"]
ignore     = ["**/.Trash-*","**/lost+found","**/Sample","**/*sample*"]

[scan]
watch_live = true
full_scan  = "03:00"               # daily local time; "manual" to disable

[plex]
enabled = false
url     = "http://localhost:32400"
token   = ""
refresh_after_moves = true

[safety]
allow_cross_drive_moves = false
undo_dir = "/var/lib/mediaorg/undo"
```

Catalog: `/var/lib/mediaorg/catalog.db`. Runs as a dedicated `mediaorg` user with read access to both drives, plus write access only if moves are enabled.

### Catalog schema

```sql
CREATE TABLE drives (
  id INTEGER PRIMARY KEY, label TEXT UNIQUE NOT NULL, root TEXT NOT NULL,
  total_bytes INTEGER, free_bytes INTEGER, mounted INTEGER NOT NULL, last_scan TEXT
);
CREATE TABLE files (
  id INTEGER PRIMARY KEY,
  drive_id INTEGER NOT NULL REFERENCES drives(id),
  rel_path TEXT NOT NULL, size_bytes INTEGER NOT NULL, mtime INTEGER NOT NULL,
  ext TEXT NOT NULL,
  kind TEXT NOT NULL,              -- movie | episode | subtitle | unknown
  title_key TEXT,                  -- normalized for matching
  title TEXT, year INTEGER, season INTEGER, episode INTEGER, episode_end INTEGER,
  quick_hash TEXT,                 -- blake3(size + first/last 1 MiB), lazy
  plex_rating_key TEXT,            -- set when Plex has matched this file
  last_seen TEXT NOT NULL,
  UNIQUE (drive_id, rel_path)
);
CREATE TABLE plex_items (           -- cached from Plex, refreshed after scans
  rating_key TEXT PRIMARY KEY, kind TEXT, title TEXT, year INTEGER,
  show_title TEXT, season INTEGER, episode INTEGER, file_path TEXT,
  thumb TEXT, view_count INTEGER, last_viewed_at INTEGER
);
CREATE TABLE problems (
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, title_key TEXT,
  detail TEXT NOT NULL, file_ids TEXT, created TEXT NOT NULL, dismissed INTEGER DEFAULT 0
);
CREATE TABLE activity (
  id INTEGER PRIMARY KEY, at TEXT NOT NULL, kind TEXT NOT NULL, message TEXT NOT NULL
);
CREATE TABLE moves (
  id INTEGER PRIMARY KEY, created TEXT, status TEXT,   -- planned|running|done|failed|undone
  plan_json TEXT NOT NULL, undo_path TEXT
);
CREATE INDEX idx_files_title ON files(title_key);
CREATE INDEX idx_files_show  ON files(title_key, season, episode);
```

### Scanning and watching

- **Full scan** walks each mounted drive, upserts changed files (size or mtime differ), and removes rows not seen. Runs at startup, on the schedule, and on "Rescan now".
- **Live watching** uses `notify` on each drive root. Debounce events for 2 s, then update affected paths. Large libraries may need `fs.inotify.max_user_watches` raised; the installer sets it via `/etc/sysctl.d/`.
- **Unmounted drive safety:** if a root is missing or empty, mark the drive `mounted = 0`, log an activity entry, and **never** delete its rows.
- Never follow symlinks out of a root. Unreadable paths are logged and skipped.
- Performance target: unchanged rescan of 20,000 files under 10 s; live change visible in the app within 5 s.

### File name parsing

- **Episode:** `S01E02`, `s1e2`, `1x02`, multi-episode `S01E01-E02` / `S01E01E02`. Show from text before the code, else the show folder.
- **Movie:** title then year as `(1999)`, `[1999]` or `.1999.` (1900 to next year).
- **Cleanup:** `.`/`_` to spaces; strip tags after the year/code (`1080p`, `2160p`, `x264`, `x265`, `HEVC`, `BluRay`, `WEB-DL`, `HDR`, bracketed groups).
- **title_key:** lowercase, no punctuation, no leading "the", single spaces.
- Folder hints from `movie_dirs` / `tv_dirs`. Anything unparsed is `unknown`.

### Checks (fill the `problems` table after each scan)

| Kind | Rule |
| --- | --- |
| `duplicate` | Same movie `title_key`+year, or same show+season+episode, in 2+ places. "Exact copy" if size and `quick_hash` match. |
| `split_show` | One show with files on both drives. |
| `missing_episode` | Gaps between lowest and highest episode found in a season. |
| `naming` | Movie with no year, episode with no code, video outside movie/TV dirs. |
| `orphan_subtitle` | Subtitle with no video of the same base name in its folder. |
| `plex_unmatched` | (Plex on) video on disk with no Plex item for its path. |
| `plex_missing` | (Plex on) Plex item whose file is not in the catalog. |

### Plex integration (optional)

All calls send `X-Plex-Token`. Read-only except refresh.

- `GET /library/sections`: find movie and TV libraries and their folder locations; warn in Settings if they don't match `movie_dirs`/`tv_dirs`.
- `GET /library/sections/{id}/all` (and episode listings for shows): fill `plex_items`, including `thumb`, `viewCount`, `lastViewedAt`, and media file paths.
- `GET /library/sections/{id}/refresh?path=<folder>`: after a move, refresh only the affected folder.
- Posters: the service fetches `thumb` images once, resizes to 300 px wide, caches in `/var/lib/mediaorg/posters/`, and serves them to the app.

### File moves

- A move is always a **plan first**: list of `(from, to)` pairs, total bytes, free space check. The app shows it; nothing happens until the user clicks Apply.
- **Same drive:** atomic rename. **Cross drive** (only if `allow_cross_drive_moves`): copy, verify size + blake3 of the full file, then delete the source.
- Subtitles move with their video. Target names follow Plex layout:
  `Movies/Title (Year)/Title (Year).ext`, `TV Shows/Show/Season 01/Show - s01e02.ext`.
- Every applied move writes an undo file (`undo_dir/<move-id>.tsv`). "Undo" replays it in reverse.
- Duplicate removal moves the chosen copy to a `.mediaorg-trash/` folder on the same drive (emptied after 30 days or manually), never an immediate delete.
- Moves run in the background; progress is reported through the API.

### HTTP API (JSON, `Authorization: Bearer <token>`)

| Method and path | Purpose |
| --- | --- |
| `GET /status` | Service version, uptime, watching state, last scan, counts. |
| `GET /drives` | Drives with size, free, mounted, file counts, space by category. |
| `GET /titles?q=&kind=&drive=&problems=&page=` | Library grid: movies and shows grouped as titles. |
| `GET /titles/{key}` | Title detail: locations per drive, seasons, files, problems, Plex info. |
| `GET /posters/{key}` | Cached poster image. |
| `GET /problems?kind=` · `POST /problems/{id}/dismiss` | Problems list. |
| `GET /activity?limit=` | Recent activity. |
| `POST /scan` | Start a full scan. |
| `POST /moves/plan` (suggestion id or explicit pairs) · `POST /moves/{id}/apply` · `POST /moves/{id}/undo` · `GET /moves/{id}` | Move workflow. |
| `GET /suggestions` | Reunite split shows, remove exact duplicates. |
| `GET /settings` · `PUT /settings` · `POST /plex/test` | Settings screen. |

## 4. Desktop app (`mediaorg`)

Dark theme by default, one window with a left sidebar. First launch asks for the service address (default `http://localhost:8740`) and token, then remembers them in `~/.config/mediaorg/app.toml`.

| Screen | v1 contents |
| --- | --- |
| **Overview** | Search box (jumps to Library results), one card per drive (path, used/total bar, movie and show counts), quick results, problem counts by kind, last scan time. |
| **Library** | Filters: All, Movies, TV, each drive, Has problems. Poster grid (Plex posters, or a coloured tile with initials if Plex is off). Title, year or season count, drive badge (drive1, drive2, both, split). Clicking a title opens a side panel: size, every folder it lives in, season completeness, problems, **Copy path** and **Show all files**. |
| **Drives** | Per drive: used/total and a block map of space by Movies, each large show, other TV and free. Suggestions panel (reunite split show, remove exact duplicate) with **Preview move** opening the move plan dialog. Recent activity list. |
| **Problems** | Table of all problems with kind filter, title, detail, Dismiss, and a link to the title. |
| **Activity** | Chronological log: files added/removed, scans, moves, errors. |
| **Settings** | Drives (list, mounted status, add/remove, "may be unplugged"), Background service (status, live watching, full scan schedule, last scan, Rescan now), Library rules, Plex (address, token, refresh after moves, Test connection), Safety (preview before moves, cross-drive moves, undo log), Appearance and about (theme, start in tray, version, catalog size, back up catalog). |

Move plan dialog: list of from → to paths, total size, free space after, Apply and Cancel; while running, a progress bar; afterwards an Undo button.

The app must stay responsive: all API calls are async, the grid loads in pages, posters load lazily.

## 5. Build phases

Each phase ends merged to `main` with CI green (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`).

1. **Foundation.** Workspace, `core` parser and catalog with migrations, parser test table of 40+ real-world names, CI. *Done when:* `cargo test` passes on the parser and catalog.
2. **Service: scan, watch, API.** Full scan, live watching, unmounted-drive safety, checks, read-only API endpoints, systemd unit. *Done when:* the service runs on the server, catalogs both drives, and `curl /titles?q=alien` returns the right drive and path.
3. **Desktop app: read-only screens.** Overview, Library, Drives (map only), Problems, Activity, Settings (view and save). *Done when:* the owner finds any title and its folder from the app, on the server and from another PC.
4. **Plex.** Section discovery, item sync, posters, `plex_unmatched`/`plex_missing` checks, Test connection. *Done when:* Library shows Plex posters and Problems lists items Plex didn't match.
5. **Safe moves.** Suggestions, move plans, apply, undo, trash folder, Plex folder refresh. *Done when:* a split show is reunited from the Drives screen with a preview, Plex shows it correctly afterwards, and Undo restores the original layout.

## 6. Testing

- Unit: parser (table-driven), title normalization, each check rule, move planner (target paths, subtitle pairing, free space).
- Integration: build a fake two-drive library in a temp dir with `tempfile`, run the service in-process, assert API responses; remove one fake drive between scans and confirm rows remain.
- Plex: mock its responses with recorded JSON fixtures (`wiremock`).
- Moves: copy-verify-delete and undo on temp dirs, including a simulated failure halfway that leaves the source intact.
- Manual: run on the real server in read-only mode (moves disabled) for a few days before enabling moves.

## 7. Install

```bash
sudo dnf install rust cargo gcc pkgconf-pkg-config sqlite-devel
cargo build --release
sudo install -m755 target/release/mediaorgd /usr/local/bin/
sudo install -m644 packaging/mediaorgd.service /etc/systemd/system/
sudo systemctl enable --now mediaorgd
install -m755 target/release/mediaorg ~/.local/bin/
```

Open port 8740 to the local subnet only if the app will run on another PC:
`sudo firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address=192.168.1.0/24 port port=8740 protocol=tcp accept'` (adjust the subnet), then `sudo firewall-cmd --reload`.

## 8. Open questions

- Mount points and current top-level folder names on each drive.
- Rough file count, to confirm performance targets.
- GUI toolkit: `iced` (pure Rust, recommended) vs `slint` (designer-friendly markup) vs Tauri (HTML/CSS front end matching the mockups exactly, but the UI is not Rust).
- Should cross-drive moves be allowed in v1, or only same-drive renames and duplicate removal?
