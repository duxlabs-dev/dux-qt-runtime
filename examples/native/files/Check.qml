import QtQuick
import QtTest
import Quickshell
import qs.Common
import qs.DCommon.Common as Shared
import qs.Modules
import qs.Services

ShellRoot {
    id: root

    readonly property string pictures: Quickshell.env("CHECK_PICTURES")
    readonly property string folder: Quickshell.env("HOME")

    function find(item, matches) {
        if (matches(item))
            return item;
        for (const child of item.children) {
            const found = find(child, matches);
            if (found)
                return found;
        }
        return null;
    }

    function entry(name, fields) {
        return Object.assign({
            "path": `${folder}/${name}`,
            "name": name,
            "displayName": "",
            "isDir": false,
            "isSymlink": false,
            "symlinkBroken": false,
            "size": 1536,
            "mtimeMs": Date.UTC(2026, 10, 3, 14, 5),
            "ctimeMs": Date.UTC(2026, 9, 1, 8, 30),
            "mode": "-rw-r--r--",
            "owner": "me",
            "iconName": "text-x-generic",
            "thumbnail": "",
            "mime": "text/plain",
            "extension": name.includes(".") ? name.split(".").pop() : "",
            "untrusted": false,
            "unreadable": false,
            "hidden": name.startsWith(".")
        }, fields);
    }

    function sample() {
        const folderLook = {
            "isDir": true,
            "size": -1,
            "iconName": "folder",
            "mime": "inode/directory",
            "mode": "drwxr-xr-x",
            "extension": ""
        };
        return ["Archive", "Music", "Projects"].map(name => entry(name, folderLook)).concat([entry("A name that is so long that it does not fit beside the columns and loses its middle to dots, as the column for names is not that wide.txt", {
                "size": 12345678
            }), entry("broken", {
                "isSymlink": true,
                "symlinkBroken": true
            }), entry("link.txt", {
                "isSymlink": true
            }), entry("locked.pdf", {
                "unreadable": true,
                "mime": "application/pdf",
                "iconName": "application-pdf"
            })], Array.from({
            "length": 293
        }, (_, i) => entry(`note ${String(i).padStart(3, "0")}.txt`, {
                "size": i * 977
            })));
    }

    readonly property QtObject files: QtObject {
        property bool connected: true
        property var userDirs: []
        property string templatesDir: ""
        property var calls: []
        property var watched: []
        property var rows: root.sample()

        signal watchEvent(var data)
        signal searchEvent(var data)
        signal sizeEvent(var data)

        function watch(path, options, done) {
            watched.push(path);
            done({
                "watchId": "watch",
                "watching": true,
                "seq": 1,
                "entries": rows,
                "total": rows.length
            });
        }

        function page(watchId, options, done) {
            watch("", options, done);
        }

        function count(paths, includeHidden, done) {
            done({
                "counts": Object.fromEntries(paths.map((path, index) => [path, {
                            "count": index + 1
                        }]))
            });
        }

        function unwatch(watchId) {}

        function call(method, params, done) {
            calls.push([method, params]);
            done?.({});
        }

        function callReporting(method, params, failed, done) {
            call(method, params, done);
        }

        function subscribeTopic(topic, handler) {}

        function unsubscribeTopic(topic, handler) {}
    }

    Component.onCompleted: {
        Quickshell.watchFiles = false;
        Shared.Style.theme = Theme;
        Shared.Style.settings = SettingsData;
        Shared.I18n.backend = I18n;
        Shared.Paths.backend = Paths;
        Shared.Log.backend = Log;
        Shared.Host.session = SessionService;
        Shared.Host.cache = CacheData;
        Shared.Host.files = root.files;
        Shared.Host.appearance = FolderAppearances;
        FileOpsService.transport = root.files;
        loader.active = true;
    }

    LazyLoader {
        id: loader

        MainWindow {
            windowId: 1
        }
    }

    // QtTest quits with 0 once no case is open.
    TestCase {
        when: false
    }

    Item {
        id: load

        property var urls: [`file://${root.folder}/dropped.txt`]

        width: 10
        height: 10
        Drag.dragType: Drag.Internal
        Drag.supportedActions: Qt.CopyAction | Qt.MoveAction
        Drag.proposedAction: Qt.CopyAction
        Drag.mimeData: ({
                "text/uri-list": urls.join("\r\n")
            })
    }

    TestCase {
        id: test

        property var list: null
        property var body: null
        property int passed: 0
        readonly property real label: 60
        readonly property real beside: 180

        name: "Files"
        when: loader.item !== null && loader.item.backingWindowVisible

        onCompletedChanged: Qt.exit(passed === 10 ? 0 : 1)

        SignalSpy {
            id: menus
            target: test.list
            signalName: "itemContextMenu"
        }

        SignalSpy {
            id: dragged
            target: test.list
            signalName: "itemDragStarted"
        }

        SignalSpy {
            id: dropped
            target: test.body
            signalName: "itemsDropped"
        }

        function save(name) {
            wait(600);
            if (root.pictures !== "")
                grabImage(loader.item.contentItem).save(`${root.pictures}/${name}.png`);
        }

        function same(actual, expected) {
            const [is, wanted] = [actual, expected].map(value => JSON.stringify(value));
            if (is !== wanted)
                console.warn(`is ${is}, not ${wanted}`);
            compare(is, wanted);
        }

        function middle(row) {
            return list.contentOrigin + row * list.rowPitch + list.rowHeight / 2 - list.contentY;
        }

        function selected() {
            return list.selection.paths.map(path => path.slice(root.folder.length + 1)).join(" ");
        }

        function initTestCase() {
            tryVerify(() => list = root.find(loader.item.contentItem, item => item.indicesIn !== undefined));
            body = root.find(loader.item.contentItem, item => item.dragScrollTargetFor !== undefined);
            tryCompare(list, "count", 300);
            wait(600);
            save("files");
        }

        function test_1_selects() {
            mouseMove(list, label, middle(2));
            save("hover");
            mouseClick(list, label, middle(1));
            same(selected(), "Music");
            mouseClick(list, label, middle(2), Qt.LeftButton, Qt.ControlModifier);
            same(selected(), "Music Projects");
            mouseClick(list, label, middle(6), Qt.LeftButton, Qt.ShiftModifier);
            same(list.selection.count, 6);
            save("selected");
            mouseClick(list, beside, middle(5));
            same(selected(), "link.txt");
            keyClick(Qt.Key_Down);
            keyClick(Qt.Key_Down, Qt.ShiftModifier);
            save("cursor");
            passed++;
        }

        function test_2_bands() {
            mousePress(list, beside, middle(4));
            mouseMove(list, beside - 20, middle(5));
            mouseMove(list, label + 10, middle(6));
            save("band");
            mouseRelease(list, label + 10, middle(6));
            same(selected(), "broken link.txt locked.pdf");
            passed++;
        }

        function test_3_menus() {
            mouseClick(list, label, middle(4));
            for (const x of [label, beside]) {
                menus.clear();
                mouseClick(list, x, middle(4), Qt.RightButton);
                same(menus.count, 1);
                const [index, atX, atY] = menus.signalArguments[0];
                same([index, atX, atY], [4, x, middle(4)]);
                same(selected(), "broken");
                save("menu");
                keyClick(Qt.Key_Escape);
                wait(400);
            }
            passed++;
        }

        function test_4_renames() {
            const path = `${root.folder}/note 001.txt`;
            body.beginRename(path);
            save("rename");
            keyClick("x");
            keyClick(Qt.Key_Return);
            same(list.renamingPath, "");
            const [, asked] = root.files.calls.find(call => call[0].includes("rename"));
            verify(JSON.stringify(asked).includes("x.txt"));
            passed++;
        }

        function test_5_scrolls() {
            mouseWheel(list, label, 100, 0, -480);
            wait(100);
            same(list.contentY, 240);
            save("scrolled");
            mouseClick(list, label, middle(8));
            same(selected(), "note 001.txt");
            mouseWheel(list, label, 100, 0, -480);
            mouseMove(list, label, 100);
            save("bar");
            keyClick(Qt.Key_End);
            same(list.contentY, list.contentHeight - list.height);
            same(selected(), "note 292.txt");
            save("end");
            keyClick(Qt.Key_Home);
            same(list.contentY, 0);
            passed++;
        }

        function test_6_drops() {
            load.parent = loader.item.contentItem;
            const move = (x, y) => {
                const at = list.mapToItem(load.parent, x, y);
                load.x = at.x;
                load.y = at.y;
            };
            move(label, middle(8));
            load.Drag.active = true;
            move(label, middle(8) + 4);
            move(label, middle(1));
            move(label + 5, middle(1));
            save("drop");
            load.Drag.drop();
            same(dropped.count, 1);
            same(dropped.signalArguments[0][0], `${root.folder}/Music`);
            load.Drag.active = true;
            move(label + 5, middle(8));
            move(label + 10, middle(8));
            load.Drag.drop();
            same(dropped.count, 2);
            same(dropped.signalArguments[1][0], root.folder);
            passed++;
        }

        function test_7_drags() {
            mousePress(list, label, middle(8));
            mouseMove(list, label + 10, middle(8) + 10);
            mouseMove(list, label + 30, middle(8) + 30);
            same(dragged.count, 1);
            same(selected(), "note 001.txt");
            same(list.contentY, 0);
            mouseRelease(list, label + 30, middle(8) + 30);
            passed++;
        }

        function test_8_changes() {
            list.model.setProperty(0, "name", "Another");
            list.model.remove(1);
            same(list.count, 299);
            save("changed");
            passed++;
        }

        function test_9_opens() {
            mouseDoubleClickSequence(list, label, middle(0));
            tryVerify(() => root.files.watched.includes(`${root.folder}/Archive`));
            passed++;
        }

        function test_a_marks() {
            body.nameHighlight = "OTE";
            save("marked");
            body.viewMode = "columns";
            save("columns");
            passed++;
        }
    }
}
