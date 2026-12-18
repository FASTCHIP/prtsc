Name:           prtsc
Version:        0.4.0
Release:        1%{?dist}
Summary:        Offline screenshot and annotation tool

License:        MIT
URL:            https://github.com/FASTCHIP/prtsc
Requires:       zenity
Requires:       xdg-utils
Requires:       libnotify
Provides:       lightshot-rs = %{version}-%{release}
Obsoletes:      lightshot-rs < 0.1.2
Source0:        %{name}-%{version}.tar.gz

%description
prtsc is a local screenshot tool for X11.
Region and fullscreen capture, annotation editor (pen, line, arrow,
rectangle, marker, text, circle, blur, pixelation, numbered markers), save / copy, tray icon,
global hotkeys, 51 sets of toolbar labels, autostart option.

%prep
%setup -q

%build
cargo build --release --locked --offline

%install
install -Dm755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dm644 assets/app_icon.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/%{name}.png
install -Dm644 packaging/%{name}.desktop %{buildroot}%{_datadir}/applications/%{name}.desktop

%files
%license LICENSE THIRD-PARTY-NOTICES.txt
%{_bindir}/%{name}
%{_datadir}/icons/hicolor/256x256/apps/%{name}.png
%{_datadir}/applications/%{name}.desktop

%changelog
* Fri Dec 18 2026 FASTCHIP - 0.4.0-1
- Reduce preview memory and texture uploads while moving annotations.
- Smooth strokes and shapes, improve text spacing and marker opacity.
* Fri Dec 18 2026 FASTCHIP - 0.3.1-1
- Fix monitor selection, settings updates, hotkey reload and X11 clipboard handling.
* Fri Dec 18 2026 FASTCHIP - 0.3.0-1
- Default to a vertical toolbar; switch orientation with F7 and side with F6.
- Add contextual controls for colour, stroke, text, blur and pixelation.
* Mon Dec 14 2026 FASTCHIP - 0.2.3-1
- Remove printing and the editor folder button. Keep folder access in the tray.
* Mon Dec 14 2026 FASTCHIP - 0.2.2-1
- Keep the toolbar on the selected monitor near the bottom of a taller display.
* Mon Dec 14 2026 FASTCHIP - 0.2.1-1
- Show toolbar hints above the button or to the side, away from the mouse pointer.
* Sun Dec 13 2026 FASTCHIP - 0.2.0-1
- Pixelate tool (X) and numbered markers (N); selectable thickness, size and colour.
- Pick, drag, restyle, retext and delete annotations; redo on Ctrl+Y and Ctrl+Shift+Z.
- New [general] auto_close and save_mode settings.
* Sun Dec 13 2026 FASTCHIP - 0.1.4-1
- Save As, local folder access, desktop notifications and About dialog.
* Sun Dec 13 2026 FASTCHIP - 0.1.3-1
- New capture icon, standalone language resources and bundled notices.
* Sun Dec 13 2026 FASTCHIP - 0.1.2-1
- Rename application, launcher, tray and package to prtsc.
* Sun Dec 13 2026 Lightshot RS - 0.1.1-1
- Fix X11 screen format, add tray and shortcuts, update editor.
* Sat Dec 12 2026 FASTCHIP - 0.1.0-1
- Initial RPM package for RED OS 8
