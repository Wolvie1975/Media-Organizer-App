# Media Organizer

Shows where every movie, TV episode, PC game, and emulated ROM lives across
your Fedora Plex server and gaming PC, what fills each disk, and what needs
attention: duplicates, shows split across drives, missing episodes, names Plex
may misread, leftover Proton/Wine prefixes, broken entries, and unknown ROMs.

**View and report only:** it never moves, renames or deletes media or game files.
The service runs with read-only access to the drives and launcher folders, and
systemd enforces it.

- `mediaorgd`: a background service on each machine (`[roles]` controls whether
  it scans `media`, `games`, or both). It catalogs everything in SQLite,
  watches for changes, and serves a small HTTP API.
- `mediaorg`: the desktop app (iced). It connects to one or both machines
  through their APIs, on the same PC or over the home network.

The full design is in [docs/BUILD_SPEC.md](docs/BUILD_SPEC.md) and
[docs/BUILD_SPEC_V2_GAMES.md](docs/BUILD_SPEC_V2_GAMES.md). For day-to-day usage on
both machines, see [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Install on the server (Fedora)

For a step-by-step walkthrough with checks and troubleshooting, see
[docs/FEDORA_SETUP.md](docs/FEDORA_SETUP.md).

From a clone of this repository, as your normal user:

```bash
sudo dnf install rust cargo gcc pkgconf-pkg-config acl openssl \
  libxkbcommon-devel wayland-devel fontconfig-devel
cargo build --release
sudo packaging/install.sh          # add --lan if the app will run on another PC
```

The script is safe to re-run. It:

1. creates the `mediaorg` system user and `/var/lib/mediaorg`;
2. writes `/etc/mediaorg/config.toml` with a random API token (kept if it
   already exists);
3. raises the inotify watch limit;
4. asks before giving the service read access (ACLs) to each data drive it
   finds;
5. installs and starts the `mediaorgd` systemd service;
6. installs the app, its icon and its launcher for your account, already
   connected to the local service.

Then open **Media Organizer** from the app grid. The first full scan starts
right away. To add Plex, go to Settings → Plex: paste the token, click Test
connection, then use **Suggest** to map Docker's folders to the drives.

**After adding a drive,** re-run `sudo packaging/install.sh` so the service
can read it, then click **Detect drives** in Settings.

**Updating:** `git pull`, `cargo build --release`, then re-run the script.

Useful commands:

```bash
systemctl status mediaorgd          # is it running?
journalctl -u mediaorgd -f          # live log
sudo grep token /etc/mediaorg/config.toml   # the token, for the app on another PC
```

### App on another PC

Run the script with `--lan`, open port 8740 to your home network only (the
script prints the `firewall-cmd` lines), and enter `http://<server>:8740` and
the token when the app first starts.

### Uninstall

```bash
sudo systemctl disable --now mediaorgd
sudo rm /etc/systemd/system/mediaorgd.service /usr/local/bin/mediaorgd /etc/sysctl.d/90-mediaorg.conf
sudo rm -r /etc/mediaorg /var/lib/mediaorg      # the catalog, settings and reports
sudo userdel mediaorg
rm ~/.local/bin/mediaorg ~/.local/share/applications/media-organizer.desktop \
   ~/.local/share/icons/hicolor/scalable/apps/media-organizer.svg
rm -r ~/.config/mediaorg
```

The ACLs on the drives stay. Remove them with
`sudo setfacl -R -x u:mediaorg,d:u:mediaorg <drive root>`.

## Reports

Problems → **Export**, or Settings → Reports, saves a CSV (for a spreadsheet)
or an HTML page (searchable and sortable) to your Downloads folder:
full inventory, all problems, duplicates, split shows, missing episodes,
naming issues, Plex mismatches, and space by drive. The service can also
write a weekly HTML summary to `/var/lib/mediaorg/reports/`.

## Development

Developed on Windows, deployed to Fedora; see "Developing on Windows" in the
spec. Before each PR:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
