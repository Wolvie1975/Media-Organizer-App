# Installing Media Organizer from RPM (v0.2.4)

## 1. Install or upgrade the RPM

First install:

```bash
sudo dnf install ./media-organizer-0.2.4-1.fc45.x86_64.rpm
```

Upgrading an existing install (preserves `/etc/mediaorg/config.toml` and `/var/lib/mediaorg/`, and restarts `mediaorgd`):

```bash
sudo dnf upgrade ./media-organizer-0.2.4-1.fc45.x86_64.rpm
```

---

## 2. Configure the machine role

### Gaming PC (`roles.games = true`, no Plex)

Replace `/mnt/roms` with your actual ROMs folder (omit `--rom-root` if you don't have ROMs yet):

```bash
sudo mediaorg-setup --role games --lan --rom-root /mnt/roms
```

This configures `media = false, games = true`, listens on `0.0.0.0:8740`, grants `mediaorg` read-only ACLs to Steam, Heroic, Faugus, RetroArch, ES-DE, and your ROM folder, restarts `mediaorgd`, and prints your API token.

### Plex Media Server (`roles.media = true`)

```bash
sudo mediaorg-setup --role media --lan
```

*(Use `--role both` if a single machine holds both media and games.)*

---

## 3. Open the firewall (for LAN access)

Allow port `8740` on your home network only (adjust `192.168.1.0/24` to match your subnet):

```bash
sudo firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address=192.168.1.0/24 port port=8740 protocol=tcp accept'
sudo firewall-cmd --reload
```

---

## 4. Connect in the desktop app

1. Open **Media Organizer** from the app grid (or run `mediaorg`).
2. On first launch, enter `http://localhost:8740` and the token printed in step 2 (or click **Skip for now**).
3. Go to **Settings → Machines** to add the second machine by its LAN address (e.g. `http://gamerig.local:8740` or `http://plexbox.local:8740`) and its token.

For full details, see [../docs/FEDORA_SETUP.md](../docs/FEDORA_SETUP.md) and [../docs/USER_GUIDE.md](../docs/USER_GUIDE.md).
