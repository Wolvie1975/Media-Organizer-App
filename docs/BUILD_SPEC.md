# Media Organizer v1: Build Spec

As of 2026-12-05 · Repo: [Wolvie1975/Media-Organizer-App](https://github.com/Wolvie1975/Media-Organizer-App) · Screen designs: [Media Organizer concepts](https://claude.ai/artifact/KH8Tufp1VrhNbtBPxbZaoG) (row "Desktop app: four screens")

## 1. Summary

Media Organizer is a native Rust desktop app, backed by a Rust background service, that shows where every movie and TV episode lives across the two drives of a Fedora 45 Plex server. It also reports duplicates, shows split across drives, missing episodes and names Plex may misread.

**v1 is view and report only.** It never moves, renames or deletes media files.

**v1 is done when** the owner can open the app, find any title and see its drive and folder in seconds, see what fills each drive, and review and export a report of problems.

### Environment

- **Server:** Fedora 45, Plex Media Server, two data drives, detected automatically (see Drive detection).
- **Library size:** about 1,937 movies and 136 TV series. Estimated 10,000 to 15,000 video and subtitle files in total.
- **Content:** mostly movies and TV. Video `mkv mp4 m4v avi mov wmv ts m2ts webm mpg mpeg`; subtitles `srt ass ssa sub idx vtt`.
- **Where the app runs:** on the server's desktop, or on another Linux PC on the home network. Both talk to the same service.

### Not in v1

Moving, renaming or deleting files (any media management); music and photo libraries; Windows/macOS builds; editing Plex's database; downloading metadata from the internet (posters come from Plex only); remote access from outside the home network; multiple users.

## 2. Architecture

Two programs share one Rust workspace:

1. **`mediaorgd` (service)** runs on the server under systemd. It owns the SQLite catalog, detects and watches the drives, runs scheduled full scans, reads from Plex, and serves a small HTTP JSON API on the LAN. It only needs read access to the drives.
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
    service/              # mediaorgd binary: drive detection, watcher, scheduler, HTTP API, Plex, reports
    app/                  # mediaorg GUI binary
  packaging/
    mediaorgd.service     # systemd unit
    media-organizer.desktop
  docs/BUILD_SPEC.md
```

### Suggested crates (use latest stable versions at build time)

| Purpose | Crate |
| --- | --- |
| GUI | `iced` (pure Rust; chosen) |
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

# Drives are detected on first start and written here; the user can rename,
# add or remove them in Settings.
[[drive]]
label = "drive1"
root  = "/mnt/media1"          # example; filled in by detection
uuid  = "…"                    # filesystem UUID, so a drive is recognized even if its mount point changes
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
```

Catalog: `/var/lib/mediaorg/catalog.db`. Runs as a dedicated `mediaorg` user with read-only access to the drives (for example via group membership or ACLs). It never writes to the media drives.

### Catalog schema

```sql
CREATE TABLE drives (
  id INTEGER PRIMARY KEY, label TEXT UNIQUE NOT NULL, root TEXT NOT NULL, uuid TEXT,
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
CREATE INDEX idx_files_title ON files(title_key);
CREATE INDEX idx_files_show  ON files(title_key, season, episode);
```

### Drive detection

The owner should not have to type mount points.

1. On first start (and when "Detect drives" is pressed in Settings), read `/proc/self/mountinfo` and list real filesystems (ext4, xfs, btrfs, ntfs, exfat and similar), skipping system mounts (`/`, `/boot`, `/home`, `/var`, `/proc`, `/sys`, `/run`, tmpfs, overlay, snap/flatpak).
2. If Plex is configured, read each library's folder locations from `GET /library/sections` and keep only the mounts that contain those folders. This finds the media drives exactly.
3. Without Plex, keep mounts that contain a folder matching `movie_dirs`/`tv_dirs`, or more than 100 video files in the top 3 levels.
4. Record each drive's filesystem UUID (from `/dev/disk/by-uuid`), so it is recognized even if its mount point changes after a reboot.
5. Show the detected drives in Settings for the owner to confirm, rename or remove. The `movie_dirs`/`tv_dirs` folder names are suggested from what Plex or the scan finds.

### Scanning and watching

- **Full scan** walks each mounted drive, upserts changed files (size or mtime differ), and removes rows not seen. Runs at startup, on the schedule, and on "Rescan now".
- **Live watching** uses `notify` on each drive root. Debounce events for 2 s, then update affected paths. Large libraries may need `fs.inotify.max_user_watches` raised; the installer sets it via `/etc/sysctl.d/`.
- **Unmounted drive safety:** if a root is missing or empty, mark the drive `mounted = 0`, log an activity entry, and **never** delete its rows.
- Never follow symlinks out of a root. Unreadable paths are logged and skipped.
- Performance target (about 15,000 files): first full scan under 2 minutes, unchanged rescan under 10 s, live change visible in the app within 5 s.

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

All calls send `X-Plex-Token`. Strictly read-only.

- `GET /library/sections`: find movie and TV libraries and their folder locations; used by drive detection and to suggest `movie_dirs`/`tv_dirs`.
- `GET /library/sections/{id}/all` (and episode listings for shows): fill `plex_items`, including `thumb`, `viewCount`, `lastViewedAt`, and media file paths.
- Posters: the service fetches `thumb` images once, resizes to 300 px wide, caches in `/var/lib/mediaorg/posters/`, and serves them to the app.

### Reports

- The service keeps the `problems` table current after every scan or live change.
- `GET /reports/{kind}` returns a report as CSV or a self-contained HTML page: full inventory, duplicates, split shows, missing episodes, naming issues, Plex mismatches, and space by drive.
- Optional weekly summary written to `/var/lib/mediaorg/reports/` (setting, off by default).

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
| `POST /drives/detect` | Re-run drive detection and return candidates. |
| `GET /reports/{kind}?format=csv\|html` | Download a report. |
| `GET /settings` · `PUT /settings` · `POST /plex/test` | Settings screen. |

## 4. Desktop app (`mediaorg`)

Dark theme by default, one window with a left sidebar. First launch asks for the service address (default `http://localhost:8740`) and token, then remembers them in `~/.config/mediaorg/app.toml`.

| Screen | v1 contents |
| --- | --- |
| **Overview** | Search box (jumps to Library results), one card per drive (path, used/total bar, movie and show counts), quick results, problem counts by kind, last scan time. |
| **Library** | Filters: All, Movies, TV, each drive, Has problems. Poster grid (Plex posters, or a coloured tile with initials if Plex is off). Title, year or season count, drive badge (drive1, drive2, both, split). Clicking a title opens a detail panel (see below). |
| **Drives** | Per drive: used/total and a block map of space by Movies, each large show, other TV and free. A "Needs attention" panel (split shows, exact duplicates with the space they use) with **Show files** linking to the title. Recent activity list. |
| **Problems** | Table of all problems with kind filter, title, detail, Dismiss, a link to the title, and **Export** (CSV or HTML). |
| **Activity** | Chronological log: files added/removed, drives mounted/unmounted, scans, errors. |
| **Settings** | Drives (detected list, mounted status, Detect drives, rename/remove, "may be unplugged"), Background service (status, live watching, full scan schedule, last scan, Rescan now), Library rules, Plex (address, token, Test connection), Reports (export inventory and problem reports, optional weekly summary), Appearance and about (theme, start in tray, version, catalog size, back up catalog). |

**Library detail panel: exact file locations.** Selecting a title must show where every file is, not just the folder:

- Summary: kind, size, drive(s), episode count, problems.
- For a movie: each video file with its **full absolute path** (e.g. `/mnt/media1/Movies/Alien (1979)/Alien (1979).mkv`), drive, size, modified date, quality parsed from the name (e.g. 1080p) and any paired subtitle files.
- For a show: season chips (S01, S02, ...); picking a season lists every episode file with the same details, and each season shows which drive it is on.
- Selecting a file highlights it and shows its full path in a copyable box.
- **Copy full path** copies the selected file's path. **Open folder** opens the containing folder in the file manager (`xdg-open`) when the app runs on the server; on another PC it is hidden unless a path mapping (e.g. `/mnt/media1` to `smb://plexbox/media1`) is set in Settings.
- `GET /titles/{key}` returns all of this, including `abs_path` for each file.

The app must stay responsive: all API calls are async, the grid loads in pages, posters load lazily.

## 5. Build phases

Each phase ends merged to `main` with CI green (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`).

1. **Foundation.** Workspace, `core` parser and catalog with migrations, parser test table of 40+ real-world names, CI. *Done when:* `cargo test` passes on the parser and catalog.
2. **Service: detect, scan, watch, API.** Drive detection, full scan, live watching, unmounted-drive safety, checks, API endpoints, systemd unit. *Done when:* the service runs on the server, catalogs both drives, and `curl /titles?q=alien` returns the right drive and path.
3. **Desktop app: read-only screens.** Overview, Library, Drives (map only), Problems, Activity, Settings (view and save). *Done when:* the owner finds any title and its folder from the app, on the server and from another PC.
4. **Plex.** Section discovery, item sync, posters, `plex_unmatched`/`plex_missing` checks, Test connection. *Done when:* Library shows Plex posters and Problems lists items Plex didn't match.
5. **Reports and polish.** CSV and HTML reports, Export buttons, optional weekly summary, packaging (`.desktop` file, systemd unit, install script). *Done when:* the owner exports a duplicates report and a full inventory, and a fresh install on the server works by following section 7.

## 6. Testing

- Unit: parser (table-driven), title normalization, each check rule, drive detection against sample `mountinfo` files.
- Integration: build a fake two-drive library in a temp dir with `tempfile`, run the service in-process, assert API responses; unmount one fake drive between scans and confirm rows remain.
- Plex: mock its responses with recorded JSON fixtures (`wiremock`).
- Read-only guarantee: a test runs a full scan and checks over a fake library and asserts no file's content, name or mtime changed.
- Manual: run on the real server for a few days and compare counts with Plex.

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

## 8. Decisions

- **Scope:** view and report only. No moving, renaming or deleting files in v1.
- **GUI toolkit:** `iced`.
- **Drives:** detected automatically (mounts + Plex library folders + filesystem UUID), confirmed in Settings.
- **Size:** about 1,937 movies and 136 TV series, estimated 10,000 to 15,000 files.
