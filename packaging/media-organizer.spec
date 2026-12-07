%global debug_package %{nil}

Name:           media-organizer
Version:        %{?_version}%{!?_version:0.1.0}
Release:        1%{?dist}
Summary:        Catalog media drives and PC/emulated games (read-only)

License:        MIT
URL:            https://github.com/Wolvie1975/Media-Organizer-App
Source0:        %{name}-%{version}.tar.gz

Requires:       acl
Requires:       glib2
Requires:       openssl
Requires(pre):  shadow-utils
Requires(post): systemd
Requires(preun): systemd
Requires(postun): systemd

%description
Media Organizer catalogs movie and TV drives (read-only), watches them for
changes, syncs metadata from Plex, and highlights duplicates, missing episodes,
naming issues, and mismatches. Includes the mediaorgd background service and
the mediaorg desktop application.

%prep
%setup -q

%build
# Prebuilt release binaries are staged by packaging/build-rpm.sh.

%install
install -D -m 0755 bin/mediaorgd %{buildroot}%{_bindir}/mediaorgd
install -D -m 0755 bin/mediaorg  %{buildroot}%{_bindir}/mediaorg
install -D -m 0755 packaging/mediaorg-setup %{buildroot}%{_bindir}/mediaorg-setup

sed 's|ExecStart=/usr/local/bin/mediaorgd|ExecStart=%{_bindir}/mediaorgd|' \
    packaging/mediaorgd.service > mediaorgd.service.rpm
install -D -m 0644 mediaorgd.service.rpm %{buildroot}%{_unitdir}/mediaorgd.service

install -D -m 0644 /dev/stdin %{buildroot}%{_sysctldir}/90-mediaorg.conf <<'EOF'
fs.inotify.max_user_watches = 524288
EOF

install -D -m 0644 /dev/stdin %{buildroot}%{_sysusersdir}/mediaorg.conf <<'EOF'
u mediaorg - "Media Organizer service" /var/lib/mediaorg /usr/sbin/nologin
EOF

sed 's|@BINDIR@|%{_bindir}|g' packaging/media-organizer.desktop > media-organizer.desktop.rpm
install -D -m 0644 media-organizer.desktop.rpm \
    %{buildroot}%{_datadir}/applications/media-organizer.desktop
install -D -m 0644 packaging/media-organizer.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/media-organizer.svg

install -d -m 0755 %{buildroot}%{_sysconfdir}/mediaorg
install -d -m 0750 %{buildroot}%{_sharedstatedir}/mediaorg
install -d -m 0750 %{buildroot}%{_sharedstatedir}/mediaorg/posters
install -d -m 0750 %{buildroot}%{_sharedstatedir}/mediaorg/reports

%pre
getent group mediaorg >/dev/null || groupadd -r mediaorg
getent passwd mediaorg >/dev/null || \
    useradd -r -g mediaorg -d %{_sharedstatedir}/mediaorg -s /usr/sbin/nologin \
    -c "Media Organizer service" mediaorg
exit 0

%post
if [ ! -f %{_sysconfdir}/mediaorg/config.toml ]; then
    if command -v openssl >/dev/null 2>&1; then
        TOKEN="$(openssl rand -hex 32)"
    else
        TOKEN="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
    fi
    umask 027
    cat >%{_sysconfdir}/mediaorg/config.toml <<EOF
# Media Organizer service bootstrap config (written by RPM install).
# Restart the service after a change:
#   sudo systemctl restart mediaorgd

[api]
listen = "127.0.0.1:8740"
token  = "$TOKEN"
EOF
    umask 022
    chown root:mediaorg %{_sysconfdir}/mediaorg/config.toml
    chmod 0640 %{_sysconfdir}/mediaorg/config.toml
fi
sysctl -q -p %{_sysctldir}/90-mediaorg.conf >/dev/null 2>&1 || :
%systemd_post mediaorgd.service

%preun
%systemd_preun mediaorgd.service

%postun
%systemd_postun_with_restart mediaorgd.service

%files
%{_bindir}/mediaorgd
%{_bindir}/mediaorg
%{_bindir}/mediaorg-setup
%{_unitdir}/mediaorgd.service
%{_sysctldir}/90-mediaorg.conf
%{_sysusersdir}/mediaorg.conf
%{_datadir}/applications/media-organizer.desktop
%{_datadir}/icons/hicolor/scalable/apps/media-organizer.svg
%dir %attr(0755,root,root) %{_sysconfdir}/mediaorg
%dir %attr(0750,mediaorg,mediaorg) %{_sharedstatedir}/mediaorg
%dir %attr(0750,mediaorg,mediaorg) %{_sharedstatedir}/mediaorg/posters
%dir %attr(0750,mediaorg,mediaorg) %{_sharedstatedir}/mediaorg/reports

%changelog
* Sun Dec 06 2026 Media Organizer <noreply@example.com> - 0.2.4-1
- Show clear empty-machine prompt on Overview/Drives and hide media search on games-only setups

* Sun Dec 06 2026 Media Organizer <noreply@example.com> - 0.2.3-1
- Detect gaming PC drives (/home, Steam libraries, ROM roots, external mounts)

* Sun Dec 06 2026 Media Organizer <noreply@example.com> - 0.2.2-1
- Show app version in window title/sidebar and add Skip for now on setup screen

* Sun Dec 06 2026 Media Organizer <noreply@example.com> - 0.2.1-1
- Hide Plex and media library rules on games-only machines

* Sun Dec 06 2026 Media Organizer <noreply@example.com> - 0.2.0-1
- v2: Linux PC & emulated games scanner, multi-machine app, and mediaorg-setup helper

* Sat Dec 05 2026 Media Organizer <noreply@example.com> - 0.1.0-1
- Initial RPM package for mediaorgd and mediaorg
