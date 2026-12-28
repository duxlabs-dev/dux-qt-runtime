//@ pragma UseQApplication
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Effects
import QtQuick.Layouts
import QtTest
import Qt.labs.folderlistmodel
import Qt.labs.platform as Platform
import Quickshell
import Quickshell.Io
import Quickshell.Widgets
import "work.js" as Work

// A small program for the order of the code: what runs at its start, as things open, while nobody
// touches it and in a frame of scrolling. DUX_TRAIN_UNTIL says how far this run goes.
ShellRoot {
    id: root
    readonly property string until: Quickshell.env("DUX_TRAIN_UNTIL") || "scroll"
    property var steps: []
    property int page: 0
    property alias shown: stage.source
    onShownChanged: said.push(shown)
    Binding { root.home: "/"; when: root.details; restoreMode: Binding.RestoreBinding }
    property bool details: false
    property list<string> said: []
    property string home: String(Platform.StandardPaths.writableLocation(Platform.StandardPaths.HomeLocation)).replace(/^file:\/\//, "")

    function end() {
        console.info("Training complete")
        Qt.quit()
    }

    function play(list) {
        steps = steps.concat(list)
        next.start()
    }

    // The first frames, and what a start still does after them.
    Component.onCompleted: {
        if (!["start", "open", "idle", "scroll", "scroll-more"].includes(until))
            throw new Error("No such run: " + until)
        const opens = until === "open" || until === "idle"
        play([[900, () => {}], ...(opens ? opening() : []), ...(until === "idle" ? [[9000, () => {}]] : [])])
    }

    function click(item, x, y) {
        input.mouseMove(item, x, y)
        input.mouseClick(item, x, y)
    }

    function pinch(by) {
        const end = by < 0, touch = input.touch ? (phase, id, x) => input.touch(phase, id, content, x, 400) : () => {}
        for (const [id, x] of [[1, 450 - by], [2, 550 + by]])
            touch(end ? "release" : by ? "move" : "press", id, x)
        input.commitTouch()
    }

    function library(round) {
        const said = Work.run(round)
        const locale = Qt.locale()
        const names = [0, 1, 6].map(d => locale.dayName(d, Locale.ShortFormat) + locale.standaloneMonthName(d)).join()
        const date = Date.fromLocaleString(locale, "2026-03-29 10:15", "yyyy-MM-dd hh:mm")
        status.text = `${said.length} ${names} ${locale.firstDayOfWeek} ${Number(1234.5).toLocaleString(locale, "f", 1)} ${Qt.formatDate(date, "ddd d")} ${Qt.md5("a").length}`
    }

    // Rows that come, move and go, and objects made by hand.
    function models() {
        rows.append([{ name: "one", size: 1 }, { name: "two", size: 2 }, { name: "three", size: 3 }])
        rows.insert(1, { name: "between", size: 4 })
        rows.setProperty(0, "name", "first")
        rows.move(0, 2, 1)
        rows.remove(1)
        for (let i = 0; i < rows.count; ++i)
            rows.set(i, { size: rows.get(i).size + 1 })
        const made = small.createObject(content, { width: 10, height: 10, color: "red" })
        made.destroy(100)
        Qt.createQmlObject("import QtQuick; Item { property int n: 1 }", content, "made").destroy()
        const component = Qt.createComponent("Icon.qml")
        if (component.status === Component.Ready)
            component.createObject(content, { text: "star" }).destroy()
        Quickshell.execDetached(["true"])
        const hear = count => said.push(home + count)
        Entries.read.connect(hear)
        Entries.read(rows.count)
        Entries.read.disconnect(hear)
        const bag = {}
        for (const name of ["a", "b", page + "c"])
            bag[name] = (bag[name] ?? 0) + name.length
        said.push("%1 of %2".arg(bag.a).arg(3), Object.keys(bag).join())
        rows.countChanged.connect(() => said = [...said, "more"])
        const list = stage.item
        list.positionViewAtIndex(9, ListView.Center)
        list.currentIndex = 4
        list.incrementCurrentIndex()
        const at = list.currentItem?.mapToItem(content, 0, 0) ?? Qt.point(0, 0)
        const under = content.childAt(at.x, at.y + 4)
        said = said.concat([String(under), String(content.children.length), page.toString().padStart(2, "0")])
        status.opacity = Qt.binding(() => page === 3 ? 0.9 : 1)
        console.debug(Quickshell.iconPath("folder", true), DesktopEntries.applications.values.length, content.Screen.width, content.Window.active, Quickshell.screens.length)
        Qt.callLater(root.library, 2)
    }

    function opening() {
        return [
            [60, () => input.mouseMove(content, 400, 200)],
            [150, () => click(content, 420, 220)],
            [150, () => click(content, 420, 275)],
            [250, () => input.mouseClick(content, 420, 275, Qt.RightButton)],
            [250, () => input.keyPress(Qt.Key_Escape)],
            [250, () => menu.open()],
            [250, () => menu.close()],
            [300, () => popup.active = true],
            [120, () => popup.item?.press()],
            [250, () => popup.active = false],
            [60, () => input.mousePress(content, 40, 520)],
            [30, () => input.mouseMove(content, 60, 520)],
            [30, () => input.mouseMove(content, 90, 520)],
            [30, () => input.mouseRelease(content, 90, 520)],
            [60, () => library(1)],
            [60, () => models()],
            [100, () => search.forceActiveFocus()],
            [60, () => { input.keyPress("n"); input.keyRelease("n") }],
            [60, () => { input.keyPress("o"); input.keyRelease("o") }],
            [60, () => { input.keyPress(Qt.Key_Left, Qt.ShiftModifier); input.keyRelease(Qt.Key_Left, Qt.ShiftModifier) }],
            [60, () => { input.keyPress(Qt.Key_Backspace); input.keyRelease(Qt.Key_Backspace) }],
            [60, () => { input.keyPress("a", Qt.ControlModifier); input.keyRelease("a", Qt.ControlModifier) }],
            [150, () => { input.keyPress(Qt.Key_Backspace); input.keyRelease(Qt.Key_Backspace) }],
            [60, () => { input.keyPress(Qt.Key_Tab); input.keyRelease(Qt.Key_Tab) }],
            [400, () => page = 1],
            [100, () => input.mousePress(content, 500, 300)],
            [30, () => input.mouseMove(content, 520, 300)],
            [30, () => input.mouseMove(content, 560, 300)],
            [100, () => input.mouseRelease(content, 560, 300)],
            [60, () => pinch(0)],
            [30, () => pinch(30)],
            [30, () => pinch(60)],
            [30, () => pinch(-1)],
            [400, () => page = 2],
            [200, () => input.mouseWheel(content, 700, 500, Qt.NoButton, Qt.NoModifier, 0, -240)],
            [400, () => page = 3],
            [400, () => details = true],
            [400, () => details = false],
            [400, () => dialog.open()],
            [300, () => dialog.accept()],
            [200, () => note.open()],
            [200, () => click(content, 40, 600)],
            [300, () => Colors.dark = !Colors.dark],
            [200, () => Colors.recent = [new Date().toISOString(), page]],
            [300, () => page = 0],
            [100, () => input.mouseMove(content, 500, 400)]
        ]
    }

    Timer {
        id: next
        interval: root.steps[0]?.[0] ?? 0
        onTriggered: {
            const [step, ...rest] = root.steps
            step[1]()
            root.steps = rest
            if (rest.length)
                start()
            else if (root.until.startsWith("scroll"))
                wheel.running = true
            else
                root.end()
        }
    }

    // Turns of a wheel, then flicks there and back.
    FrameAnimation {
        id: wheel
        running: false
        readonly property int frames: root.until === "scroll" ? 240 : 720
        onTriggered: {
            if (currentFrame >= frames)
                root.end()
            else if (currentFrame % 240 >= 120)
                currentFrame % 60 || stage.item.flick(0, currentFrame % 240 < 180 ? 2500 : -2500)
            else if (currentFrame % 4 === 0)
                input.mouseWheel(content, 500, 400, Qt.NoButton, Qt.NoModifier, 0, -60)
        }
    }

    TestEvent { id: input }
    Bar { now: clock.date }
    PersistentProperties { id: kept; reloadableId: "order"; property int page: root.page }
    SystemClock { id: clock; precision: SystemClock.Seconds }
    IpcHandler {
        target: "order"
        function show(page: int): string { root.page = page; return "shown" }
    }
    Connections {
        target: Entries
        function onRead(count) { status.text = qsTr("%n entries", "", count) }
    }
    SocketServer {
        id: server
        active: true
        path: `${Quickshell.env("XDG_RUNTIME_DIR")}/order.sock`
        handler: Socket {
            parser: SplitParser { onRead: line => { status.text = JSON.parse(line).text } }
        }
    }
    Socket {
        path: server.path
        connected: server.active
        onConnectedChanged: if (connected) { write(JSON.stringify({ text: "Ready", at: Date.now() }) + "\n"); flush() }
    }
    ListModel { id: rows; dynamicRoles: false }
    Component { id: small; Rectangle { Drag.active: false } }
    Instantiator {
        model: rows
        delegate: QtObject { required property string name; required property int size; readonly property string both: name + size }
        onObjectAdded: (index, object) => console.debug(index, object.both)
    }
    FolderListModel { id: folder; folder: Qt.resolvedUrl("."); nameFilters: ["*.qml", "*.js"]; showDirsFirst: true; sortField: FolderListModel.Time; onCountChanged: if (count) sortField = FolderListModel.Name }
    LazyLoader {
        id: popup
        PopupWindow {
            function press() { root.click(first, 20, 20) }
            anchor { window: window; rect { x: 300; y: 80 } edges: Edges.Bottom; gravity: Edges.Bottom }
            implicitWidth: 320
            implicitHeight: 280
            visible: true
            color: "transparent"
            ClippingRectangle {
                anchors { fill: parent; margins: 10 }
                radius: 18
                color: Colors.raised
                border { width: 1; color: Colors.accent }
                Column {
                    anchors { fill: parent; margins: 12 }
                    spacing: 8
                    Pill { id: first; text: "Press"; icon: "bolt"; onClicked: chosen = !chosen }
                    Repeater {
                        model: ScriptModel { values: [...Entries.days.keys()].slice(0, 5) }
                        Text { required property string modelData; text: modelData; color: Colors.ink; textFormat: Text.PlainText }
                    }
                }
            }
        }
    }

    FloatingWindow {
        id: window
        visible: true
        title: "Order"
        implicitWidth: 1100
        implicitHeight: 760
        color: Colors.surface
        mask: Region { item: content; Region { x: 4; y: 4; width: 20; height: 20; intersection: Intersection.Subtract } }

        Shortcut { sequences: ["Ctrl+F", StandardKey.Find]; onActivated: search.forceActiveFocus() }
        Shortcut { sequence: "Escape"; enabled: root.details; onActivated: root.details = false }

        RowLayout {
            id: content
            anchors.fill: parent
            spacing: 0
            FocusScope {
                Layout.fillHeight: true
                implicitWidth: 200
                Rectangle { anchors.fill: parent; color: Colors.raised }
                Column {
                    anchors { fill: parent; margins: 12 }
                    spacing: 6
                    Text { id: status; color: Colors.ink; font { family: Colors.face; pixelSize: 18; letterSpacing: 0.2 } }
                    Repeater {
                        model: [{ text: "Entries", icon: "list" }, { text: "Drawing", icon: "brush" }, { text: "Settings", icon: "settings" }, { text: "Days", icon: "today" }]
                        Pill {
                            required property var modelData
                            required property int index
                            width: parent.width
                            text: modelData.text
                            icon: modelData.icon
                            chosen: root.page === index
                            onClicked: root.page = index
                        }
                    }
                    Text { text: Qt.formatDateTime(clock.date, "hh:mm:ss") + "\n" + clock.date.toLocaleString(Qt.locale("de_DE"), "dddd, d. MMMM"); color: Colors.ink; lineHeight: 1.2 }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0
                Rectangle {
                    Layout.fillWidth: true
                    Layout.margins: 10
                    implicitHeight: 40
                    radius: 20
                    color: Colors.raised
                    TextInput {
                        id: search
                        anchors { fill: parent; leftMargin: 16; rightMargin: 16 }
                        verticalAlignment: TextInput.AlignVCenter
                        clip: true
                        color: Colors.ink
                        selectionColor: Colors.accent
                        selectByMouse: true
                        onTextChanged: wait.restart()
                        cursorDelegate: Rectangle {
                            width: 2
                            color: Colors.accent
                            SequentialAnimation on opacity { loops: Animation.Infinite; NumberAnimation { to: 0; duration: 400 } NumberAnimation { to: 1; duration: 400 } }
                        }
                        Text { anchors.verticalCenter: parent.verticalCenter; visible: !search.text; text: qsTr("Search"); color: Colors.faded(Colors.ink, 0.5) }
                    }
                    Timer { id: wait; interval: 40; onTriggered: Entries.search = search.text }
                }
                Loader {
                    id: stage
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    source: ["Browser.qml", "Drawing.qml", "Settings.qml", "Days.qml"][root.page]
                    onLoaded: {
                        if (item.opened)
                            item.opened.connect(() => root.details = true)
                        if (item instanceof Days)
                            item.now = Qt.binding(() => clock.date)
                        appear.restart()
                    }
                    ParallelAnimation {
                        id: appear
                        NumberAnimation { target: stage.item; property: "opacity"; from: 0; to: 1; duration: 200 }
                        NumberAnimation { target: stage; property: "scale"; from: 0.97; to: 1; duration: 200; easing { type: Easing.BezierSpline; bezierCurve: [0.2, 0, 0, 1, 1, 1] } }
                    }
                }
            }
        }

        Menu {
            id: menu
            x: 400
            y: 200
            MenuItem { text: "Open"; onTriggered: root.details = true }
            MenuSeparator {}
            MenuItem { text: "Hidden files"; checkable: true; checked: true }
        }
        Dialog {
            id: dialog
            anchors.centerIn: parent
            modal: true
            title: "Name"
            standardButtons: Dialog.Ok | Dialog.Cancel
            contentItem: TextField { text: "Untitled"; Component.onCompleted: selectAll() }
            enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150 } }
            exit: Transition { NumberAnimation { property: "opacity"; to: 0; duration: 100 } }
        }
        Popup {
            id: note
            x: 300
            y: 60
            width: 260
            height: 180
            focus: true
            closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
            parent: Overlay.overlay
            background: Rectangle { radius: 14; color: Colors.raised; border { width: 1; color: Colors.accent } }
            ListView { anchors.fill: parent; model: folder; delegate: Text { required property string fileName; required property date fileModified; text: fileName + " " + Qt.formatDate(fileModified, Qt.DefaultLocaleShortDate); color: Colors.ink } }
        }
        Rectangle {
            id: carried
            width: 40
            height: 40
            x: 20
            y: 500
            radius: 8
            color: carry.containsPress ? Colors.accent : Colors.raised
            Drag.active: carry.drag.active
            Drag.keys: ["text/uri-list"]
            Drag.mimeData: ({ "text/uri-list": "file:///tmp" })
            IconImage { anchors.centerIn: parent; implicitSize: 24; source: "image://icon/folder" }
            MouseArea { id: carry; anchors.fill: parent; drag { target: carried; axis: Drag.XAxis; maximumX: 200 } }
            states: State { name: "away"; when: root.details; AnchorChanges { target: carried; anchors.left: carried.parent.left } PropertyChanges { target: carried; opacity: 0.5 } }
            transitions: Transition { AnchorAnimation { duration: 100 } NumberAnimation { property: "opacity"; duration: 100 } }
        }
        DropArea { anchors.fill: parent; keys: ["text/uri-list"]; onDropped: drop => console.debug(drop.text) }
        Rectangle {
            id: pane
            width: 340
            height: parent.height
            x: parent.width
            color: Colors.raised
            layer { enabled: state === "open"; effect: MultiEffect { shadowEnabled: true; shadowBlur: 0.8; shadowColor: "#80000000"; blurMax: 24 } }
            states: State { name: "open"; when: root.details; PropertyChanges { pane.x: pane.parent.width - pane.width } }
            transitions: Transition { SequentialAnimation { NumberAnimation { property: "x"; duration: 200; easing.type: Easing.OutCubic } ScriptAction { script: pane.focus = root.details } } }
            Loader {
                anchors { fill: parent; margins: 16 }
                active: root.details
                source: "Details.qml"
            }
        }
    }
}
