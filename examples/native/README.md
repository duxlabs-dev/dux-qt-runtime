# A Rune view in a QML window

Run from the workspace root on Linux or macOS.

```sh
cargo run -p dux-qt-runtime --features native --example native
```

Press the pill to advance the counter. QML owns the count and the colors. Both views
read them through bindings. At five books the accent changes. Press the hint between
the two Rune dividers to change its text and the spacing. Edit Main.qml while the
app runs to reload it. Rust changes need a rebuild.

## Snapshots

Use `#[qml(snapshot)]` for displays like ProgressCard that can rebuild from properties
alone. For one button covering the whole item use `#[qml(snapshot_button)]` as in
ProgressPill. It rebuilds on first input and keeps the tree while hovered, pressed,
focused or animating. At rest both keep only their paint. Snapshots of one type are drawn
together on one tree. Keep the
default live tree for local state, partial hit areas, editors, scrolling, double clicks
and transitions across changes.

Add `#[qml(instant)]` to a live view that shows a property change at once, such as a
delegate in a list. By default a text whose place changes with its width slides there.

## Put QML in a view

See [note.rs](note.rs) and [Hint.qml](Hint.qml). Implement `View` for the host.
In `View::new` or in a QML method call `Mount::<Self>::component` with the host, a
stable key, the component URL and initial properties, including required ones. Keep the
returned `QmlElement`. Dropping it destroys the component. Give the QML root an implicit size, or size it with `child.element().size(28., 30.)`. Use `child.element()` once in
the layout and `child.object()` to reach its properties and signals outside rendering.
The slot assigns the root's final geometry and clips its contents. Leave the child
out of the layout to hide it. Its state lives as long as the `QmlElement`. Use a live tree
and leave the highest effect marks free, one per child starting at u32::MAX.

## Open a live editor

A QML method can call `Mount::<Self>::update(object, |state, tx| ...)` to change
local state and request focus with `tx.focus_when_shown("search", false)`. Give
the field the same Rune key and call `forceActiveFocus()` on the host in QML.
The update returns false for a snapshot or if the live tree is unavailable.
Send signals through `Events` and leave calls into QML outside the update.

## A Rust bar above a QML window

Run `cargo run -p dux-qt-runtime --features native --example shelf` in a
Wayland compositor with layer shell. The first optional argument selects the
directory containing Main.qml. The second selects a QML plugin file.

The Folio button changes the palette. Type in the search slot to filter the
QML shelf. Tab to the plugin and press Return to log a minute. Both windows
read Library.qml. The plugin receives the singleton as its required
`library` property and supplies its own implicit size.

A soft reload reuses the window when the screen, layer spec and size match.
The scene and its QML slots are recreated. Removing the output destroys the scene.

Use `cargo run -p dux-qt-runtime --features native --example shelf -- --window`
to host the same bar and both QML slots in one ordinary application window.
This mode uses Window.qml as an empty engine root and omits the shelf below it.

## A Rust window and two pieces in the calendar

`calendar` opens two windows of one app. Native remote is Rust. The other is
the calendar of a dux-calendar checkout. In it a Rust bar stands in for
`Widgets/Toast.qml` and a Rust list for `Modules/views/AgendaView.qml`. The
checkout is only read and needs no change.

```sh
cargo build -p dux-qt-runtime --features native --example calendar
target/debug/examples/calendar <dux-calendar>/quickshell
```

`--qml-toast` and `--qml-agenda` before the path keep the calendar's own. The calendar's
daemon isn't needed. Settings go to the usual folders, so set `HOME` and the
`XDG_*_HOME` variables to a scratch folder to leave yours alone.

[Remote.qml](calendar/Remote.qml) is the root of the Rust window. It binds the
view's properties to the calendar's singletons and turns its signals into calls
on them. `App::toplevel` takes what `engine.create` returns for it.
[Snackbar.qml](calendar/Snackbar.qml) does the same for the bar.
[Agenda.qml](calendar/Agenda.qml) has the properties and signals of the view it
replaces and hands [the list](calendar/agenda.rs) its days as an array of objects.
It names the list with `scroll_bar`, and [Scroller.qml](calendar/Scroller.qml) hands it the
calendar's own scroll bar.

[Check.qml](calendar/Check.qml) presses, scrolls, drags the bar of and changes the agenda in the
calendar's own window, with events of its own. It opens no window on the screen,
ends with 0 when all passed and writes pictures to `CHECK_PICTURES`.

```sh
mkdir -p check/shell check/pictures check/home
ln -s <dux-calendar>/quickshell/* check/shell
ln -sf "$PWD/examples/native/calendar/Check.qml" check/shell/shell.qml
env -i PATH=/usr/bin:/bin HOME=$PWD/check/home QT_QPA_PLATFORM=headless \
  CHECK_PICTURES=$PWD/check/pictures target/debug/examples/calendar check/shell
```

For Calendar, Files, Launcher, Control center and the combined shell, use the same `Check.qml` that
was built into the example. The example runs it first with the app's QML and
then with the replacement. It fails if either run fails or the replacement logs
a warning or error absent from the first run. Repeated messages count once.

With `--qml-agenda` it does the same with the view in QML.

To check on a Mac, in this order:

1. Both windows have a title bar and sharp text. The calendar shows a light bar
   that says "This bar is a native piece".
2. Press Answer in the bar. It fades and Native remote counts 1 answer.
3. Press Day, Week, Month and Agenda in Native remote. The calendar follows.
   Change the view in the calendar. The highlighted button follows.
4. Page to another month in the calendar. The title of Native remote follows.
5. Type in the message field, with a dead key (Option+U, U), an input method and
   Cmd+A, Cmd+C, Cmd+V. Return sends the text to the bar.
6. Turn on Keyboard navigation in System Settings, Keyboard. In the window with
   the keyboard, Tab goes from the field to Send, Day, Week, Month, Agenda and
   the field again, with a ring around each button. Return presses. The ring goes
   while another window has the keyboard and comes back with it. With the setting
   off Tab stays in the field, as in the calendar. The days take the pointer only.
7. Scroll the days with the trackpad. Let it coast and hit both ends.
   Press a day. The calendar opens a new event on it.
8. Resize Native remote, move it to a screen of another scale and make it full screen.
9. Close the calendar with Cmd+W and press Month. It opens again.
10. VoiceOver reads the buttons, the field and the bar, and Control+Option+Space
    presses them.
11. Press Agenda in Native remote. With events of the next two weeks, press one,
    Cmd+press one, right-click one and a day's name, and scroll with the trackpad.
    The scroll bar shows while you scroll and goes after. Drag it, and press above
    and below it. Start once with `--qml-agenda` to compare.
12. Cmd+Q ends the app.

## A Rust list in a file manager

`files` opens the window of a dux-files checkout with a Rust list in place of
`DCommon/FileBrowser/FileListView.qml`, in the list and in the columns. The checkout
is only read and needs no change.

```sh
cargo build -p dux-qt-runtime --features native --example files
target/debug/examples/files <dux-files>/quickshell
```

`--qml-list` before the path keeps the QML list. It shows files once the daemon of
dux-files runs. Set `HOME` and the `XDG_*_HOME` variables to a scratch folder to leave your
settings alone.

[rows.rs](files/rows.rs) reads the rows from the app's `ListModel` and asks QML for the text of
the cells. It draws them and tells which one was pressed, opened or dragged.
[FileList.qml](files/FileList.qml) has the properties, functions and signals of the list it replaces.
The app's own QML does the rest around it: scrolling, the rubber band, the field for a new name, the
menu, what is dragged out and the drop areas over the folders.

What differs from the QML list:

- A press shows a plain tint, not the ripple.
- A folder that the user gave a colour or an emblem shows without them.
- A filter's bar above the list scrolls sideways with it.
- On a Mac at scale 1 the app's text has coloured edges and the piece's is grey. A long name may
  lose a letter more or less to its dots.

[Check.qml](files/Check.qml) selects, draws the rubber band, opens the menu, renames, scrolls, drops,
drags and opens a folder in the app's own window, with files and events of its own. Run it as
the calendar's, with `files` for `calendar` and `<dux-files>` for the checkout. With `--qml-list` it does
the same with the list in QML.

To check on a Mac: scroll with the trackpad and let it coast, drag a file to the Finder and one
from there onto a folder, start a rubber band between two columns, press Return on a new name.

## Launcher results in the shell

`launcher` replaces `Modals/DLauncherV2/ResultsList.qml` at startup. The shell checkout stays
unchanged. Use a separate session and scratch home as for the other examples.

```sh
cargo build -p dux-qt-runtime --features native --example launcher
target/debug/examples/launcher <shell>/quickshell
```

Pass `--qml-list` before the path to run the original with the same binary.

[SearchResults.qml](launcher/SearchResults.qml) keeps the shell's section headers and scroll
controls. The launcher owns the search field, keys, selection, actions and menus.
[Results](launcher/results.rs) reads the visible entries of `controller.flatModel` by index,
lays out virtual rows in list, grid and icons modes and sends presses and drags back to QML.
It marks only the range the controller put in bold. As in the QML row, changing the markup
on the same item in place can leave the old range visible until the item is replaced.

[Check.qml](launcher/Check.qml) runs with a test window, the shell's controller and sample
applications and plugin results. Run the calendar check commands with `launcher` in place of
`calendar` and the shell checkout in place of the calendar checkout. Repeat with `--qml-list`.
The check covers highlights on retained and replaced items, arrow keys, Page Down, Return,
hover, clicks, menu coordinates, wheel scrolling, a collapsed section, a plugin action, view
changes, creating a folder by dragging, holding a tile and cancelling with Escape. The check
intercepts launch and folder creation. It saves pictures for comparing icons and placement.
The Rust test checks the accessible name, description and selection without markup.

```sh
cargo test -p dux-qt-runtime --features native --example launcher
```

The example keeps the original list for an empty search result, right-to-left layout, dmenu,
files and clipboard sections, the plugin browser, horizontal cards, image tiles, previews
and folders. If a section needs the original, it draws all the sections together.

Differences from the original in the Rust rows:

- Selection moves at once. A press tints the row without the ripple or the draw-in.
- The dragged tile follows the pointer without the lift animation or shadow. A drop target
  changes colour without growing. Touch scrolling during a hold is unverified.
- Long labels may wrap or elide differently. Icons with an SVG corner decoration and
  animated images lack their special rendering.
- A refresh above the first visible row can change which row stays at the top. Resizing
  recomputes the grid as the available height changes.

## Control center

`control-center` replaces `Modules/ControlCenter/ControlCenterContent.qml` at startup.
Run the shell in a separate session with a scratch home.

```sh
cargo build -p dux-qt-runtime --features native --example control-center
target/debug/examples/control-center <shell>/quickshell
```

Pass `--qml-content` before the path for the original panel in the same binary.

[PanelGrid](control-center/grid.rs) packs single-row tiles in half-column steps.
It settles saved positions and shrinks rows made up entirely of small tiles.
[PanelAction](control-center/panel.rs) draws the settings, lock, power and edit
buttons up to two columns wide. [Panel.qml](control-center/Panel.qml) connects
the shell's widget model, page gestures, shortcuts, page dots and detail band.
The shell draws wider buttons, sliders, the user tile, plugins and service controls.

### Differences from the original

- Compact buttons tint on press without a ripple or shape change.
- Entering edit mode or opening audio input or output details builds the original
  QML panel. It stays in use until the host unloads the panel.
- The example also uses the original panel for fixed row counts, groups, tiles
  other than one row high, sliders narrower than two columns and page indices
  greater than the widget count.

### Check the panel

[Check.qml](control-center/Check.qml) uses a test host that records actions.
It checks row height, saved positions, Tab, Return, settings and screenshot
actions, the dots, Ctrl+Page Up and Ctrl+Page Down, reopening on the second
page, color picker activation, screenshot details, F2 and Escape.

On Linux, use a private bus for both runs. With a disconnected bus the same
QML can log different service warnings from run to run.

```sh
cargo test -p dux-qt-runtime --features native --example control-center
mkdir -p check/shell check/pictures check/home
ln -s <shell>/quickshell/* check/shell
ln -sf "$PWD/examples/native/control-center/Check.qml" check/shell/shell.qml
env -i PATH=/usr/bin:/bin HOME="$PWD/check/home" QT_QPA_PLATFORM=headless \
  CHECK_PICTURES="$PWD/check/pictures" dbus-run-session -- sh -c '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    exec target/debug/examples/control-center check/shell'
```

## Three pieces in the shell

`native-shell` starts the same shell checkout with launcher results, control center
content and the notification button on the bar. Everything else stays in QML.
Use a scratch home and a separate Wayland session. Include `notificationButton`
in the bar configuration to see all three pieces.

```sh
cargo build -p dux-qt-runtime --features native --example native-shell
target/debug/examples/native-shell <shell>/quickshell
```

Pass `--qml` before the path to run the same binary without registering any pieces.

[main.rs](shell/main.rs) installs the two views above with their usual fallbacks.
They share the launcher's theme with [Bell](shell/notifications.rs), a snapshot
that draws the bell and unread dot. [Notifications.qml](shell/Notifications.qml)
uses the shell's pill for sizing, hover and clicks. Its middle press uses the
pill's middle-click signal to toggle Do Not Disturb. The shell opens both popups.

[Check.qml](shell/Check.qml) puts all three in one test window. It checks which
views loaded, the unread dot, all three mouse buttons, search selection and
changing pages without losing the selection. Run the [panel check](#check-the-panel)
with `native-shell` for the example and `examples/native/shell/Check.qml` as
the link target. The check compares diagnostics with an all-QML run.
