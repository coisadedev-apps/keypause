Name:           keypause
Version:        1.2.0
Release:        1%{?dist}
Summary:        Temporarily lock your keyboard, your mouse or both

SourceLicense:  GPL-3.0-only
# Licenças das dependências: saída do %%cargo_license_summary.
License:        GPL-3.0-only AND Unicode-3.0 AND MIT AND Unlicense AND (Apache-2.0 OR MIT) AND (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT) AND (MIT OR Apache-2.0 OR LGPL-2.1-or-later) AND (Zlib OR Apache-2.0 OR MIT)
URL:            https://github.com/coisadedev-apps/keypause
Source0:        %{url}/archive/v%{version}/%{name}-%{version}.tar.gz
# Gerado pelo packaging/linux/make-srpm.sh (cargo vendor-filterer, só o que o Linux usa).
Source1:        %{name}-%{version}-vendor.tar.xz

# ponytail: o vendor é filtrado para x86_64; para outras arquiteturas, gerar com mais --platform.
ExclusiveArch:  x86_64

BuildRequires:  cargo-rpm-macros >= 24
BuildRequires:  systemd-rpm-macros
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

Recommends:     (gnome-shell-extension-appindicator if gnome-shell)

%description
KeyPause temporarily locks your keyboard, your mouse or both, to clean the
keyboard or let a child watch a video without messing anything up. It lives in
the system tray; Control+Alt+L unlocks everything at any time. It works on
Wayland and X11. It never records or sends keystrokes.

%prep
%autosetup -a1
%cargo_prep -v vendor

%build
%cargo_build
%{cargo_license_summary}
%{cargo_license} > LICENSE.dependencies
%{cargo_vendor_manifest}

%install
%cargo_install
install -Dpm0644 packaging/linux/70-keypause.rules %{buildroot}%{_udevrulesdir}/70-keypause.rules
install -Dpm0644 packaging/linux/io.github.coisadedev_apps.keypause.desktop -t %{buildroot}%{_datadir}/applications
install -Dpm0644 packaging/linux/io.github.coisadedev_apps.keypause.metainfo.xml -t %{buildroot}%{_metainfodir}
install -Dpm0644 packaging/linux/keypause_128.png %{buildroot}%{_datadir}/icons/hicolor/128x128/apps/io.github.coisadedev_apps.keypause.png
install -Dpm0644 assets/keypause_512.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/io.github.coisadedev_apps.keypause.png

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/io.github.coisadedev_apps.keypause.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/io.github.coisadedev_apps.keypause.metainfo.xml

# O %%udev_rules_update é vazio no Fedora atual (o systemd recarrega as regras num gatilho no
# fim da transação, depois do %%post). Recarregar aqui garante que o trigger já usa a regra
# nova: a permissão vale nos teclados e mouses conectados, sem reiniciar a sessão.
%post
udevadm control --reload || :
udevadm trigger --subsystem-match=input --action=change || :

# Sem %%postun: o gatilho do systemd recarrega as regras, mas a permissão já dada (ACL do
# uaccess) só sai ao reiniciar a sessão. O README avisa.

%files
%license LICENSE LICENSE.dependencies cargo-vendor.txt
%doc README.md README.pt-BR.md
%{_bindir}/keypause
%{_udevrulesdir}/70-keypause.rules
%{_datadir}/applications/io.github.coisadedev_apps.keypause.desktop
%{_metainfodir}/io.github.coisadedev_apps.keypause.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.github.coisadedev_apps.keypause.png

%changelog
* Tue Dec 15 2026 igorgbr - 1.2.0-1
- First Linux version
