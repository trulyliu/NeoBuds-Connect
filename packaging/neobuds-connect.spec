Name:           neobuds-connect
Version:        %{_version}
Release:        1%{?dist}
Summary:        Linux desktop controller for Edifier NeoBuds Evo Bluetooth earbuds

License:        MIT
URL:            https://github.com/trulyliu/NeoBuds-Connect
Requires:       bluez
Recommends:     google-noto-sans-cjk-fonts

%global debug_package %{nil}
%global __strip /bin/true

%description
A Rust (eframe/egui) Linux desktop companion application for controlling
Edifier NeoBuds Evo Bluetooth earbuds over Classic Bluetooth SPP (RFCOMM),
including ANC & Ambient Sound modes, Touch Controls, LDAC/LHDC HD audio
codec selection, EQ presets, Game Mode, Dual-Device connection, and native
system tray integration.

%install
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}%{_datadir}/applications
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/256x256/apps
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/scalable/apps
mkdir -p %{buildroot}%{_docdir}/%{name}

install -m 0755 %{_sourcedir}/neobuds-evo-pc %{buildroot}%{_bindir}/neobuds-evo-pc
install -m 0644 %{_sourcedir}/neobuds-connect.desktop %{buildroot}%{_datadir}/applications/neobuds-connect.desktop
install -m 0644 %{_sourcedir}/neobuds-connect.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/neobuds-connect.png
install -m 0644 %{_sourcedir}/neobuds-connect.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/neobuds-connect.svg
install -m 0644 %{_sourcedir}/README.md %{buildroot}%{_docdir}/%{name}/README.md
install -m 0644 %{_sourcedir}/CHANGELOG.md %{buildroot}%{_docdir}/%{name}/CHANGELOG.md
install -m 0644 %{_sourcedir}/LICENSE %{buildroot}%{_docdir}/%{name}/LICENSE

%files
%{_bindir}/neobuds-evo-pc
%{_datadir}/applications/neobuds-connect.desktop
%{_datadir}/icons/hicolor/256x256/apps/neobuds-connect.png
%{_datadir}/icons/hicolor/scalable/apps/neobuds-connect.svg
%doc %{_docdir}/%{name}/README.md
%doc %{_docdir}/%{name}/CHANGELOG.md
%license %{_docdir}/%{name}/LICENSE
