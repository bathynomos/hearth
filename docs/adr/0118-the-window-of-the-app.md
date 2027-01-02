# 0118: The window of the app is Qt Quick Controls, with the style of each system

Status: accepted, built for preparing games. Completes [0091](0091-the-preparation-tool.md) and [0106](0106-the-app-of-the-home-service-and-its-books.md), which left what the window is written with to its own record, and adds macOS to the systems of 0091.

## Context
One app for a computer and a phone shows books and games, prepares games and writes USB drives. The project owner wants it to look like the system it runs on: Windows 11, macOS, GNOME, Android. It is used with a mouse, a keyboard or a finger there, not with a controller, unlike the interface of the console.

The interface of the console is QML on Qt 6 with Rust behind it (cxx-qt). Its design system is that of a console, and is not what this app should look like.

## Decision
- **The app is `bathynomos-companion`**: QML on Qt Quick Controls, with Rust behind it. One set of pages for every system.
- **The style of Qt draws the controls**, chosen as the app starts: `FluentWinUI3` on Windows, `macOS` on a Mac, `Material` on Android. Qt has none for GNOME: `bathynomos-gnome-style` is one, with the values of libadwaita, for what the app uses; `Basic` draws the rest. Every Linux desktop has that one, KDE too.
- **The pages write no colour and no font**: they take the palette and the font of the style, so the accent, the dark mode and the text size of the system hold. Their sizes are in one file, `Tokens.qml`, as `tools/design/check.py` asks.
- **Each system has the icons that its own apps resemble**: Fluent on Windows, Material Symbols on Android, Phosphor elsewhere, as on the console. A page names an icon by what it means, and each set has all of them.
- **Files are chosen in the dialogs of the system** (`QtQuick.Dialogs`).
- **Games are read and written outside the thread of the window**, by `bathynomos-prepare` as a library. The window hears of it by messages, and closing it stops the work.
- **One window keeps what the player sets**: the settings and the plugins ([0117](0117-plugins-of-the-preparation-tool.md)) are in the folder that the system gives to the data of a program, held by a lock. A second window prepares games without them, and says so in its settings.
- **A mode for a controller comes later**, with the design system of the console and the same Rust behind it.

## Consequences
- The app brings Qt with it on Windows and macOS: about 60 MB once packed.
- A control that the app starts to use is added to the style of GNOME, or looks like `Basic` there.
- The style of each system is that of Qt, and changes with it: screens are looked at again when Qt is updated.
- `QT_QUICK_CONTROLS_STYLE`, a variable of Qt, shows the style of another system for development. That of macOS runs there only.
- **Unverified**: a real Windows, Mac or phone. The Windows style was looked at on Linux.

## Alternatives rejected
- **A toolkit for each system** (WinUI, SwiftUI, GTK, Compose): four windows to write and keep the same.
- **A web page in a window**: no control of any system, and a second interface language beside QML.
- **The design system of the console**: right for a television, foreign on a desktop.
- **The style `Fusion` of Qt on Linux**: it looks like no desktop of today.
