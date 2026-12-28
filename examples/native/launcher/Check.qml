pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import Quickshell
import qs.Common
import qs.Services
import qs.DCommon.Common as Shared
import qs.Modals.DLauncherV2
import qs.Modals.DLauncherV2.Components
import "Modals/DLauncherV2/Scorer.js" as Scorer

ShellRoot {
    id: root

    readonly property string pictures: Quickshell.env("CHECK_PICTURES")
    property string executed: ""
    property var folder: []

    Component.onCompleted: {
        Quickshell.watchFiles = false;
        Shared.Style.theme = Theme;
        Shared.Style.settings = SettingsData;
        Shared.I18n.backend = I18n;
        Shared.Paths.backend = Paths;
        Shared.Log.backend = Log;
        Shared.Host.session = SessionService;
        Shared.Host.cache = CacheData;
        window.visible = true;
    }

    Controller {
        id: search
        gridColumns: 4
        iconColumns: 5

        function executeItem(item) { root.executed = item.id; }
        function createFolderWith(ids) { root.folder = ids; }
    }

    function populate(mode, query, collapsed = false) {
        const icons = ["folder", "web-browser", "utilities-terminal", "text-editor"];
        const apps = Array.from({ length: 60 }, (_, i) => ({
            id: "app" + i, name: "Café & Paper " + i, subtitle: "Open paper " + i, type: "app",
            iconType: "image", icon: icons[i % icons.length], section: "apps", pinned: i === 1, data: {}
        }));
        const plugin = { id: "recent", name: "Recent papers", subtitle: "Three documents", section: "papers",
            iconType: "material", icon: "history", type: "plugin", badgeLabel: "Papers", data: {} };
        const groups = [
            { id: "apps", title: "Applications", icon: "apps", collapsed, items: apps },
            { id: "papers", title: "Library", icon: "book", items: [plugin], collapsed: false }
        ];
        search.sectionViewModes = { apps: mode, papers: "list" };
        search.viewModeVersion++;
        search.searchQuery = query;
        search._applyHighlights(groups, query);
        search.flatModel = Scorer.flattenSections(groups);
        search.sections = groups;
        search.selectIndex(collapsed ? 2 : 1);
        list.resetScroll();
    }

    FloatingWindow {
        id: window
        implicitWidth: 520
        implicitHeight: 420
        color: Theme.surface

        ResultsList {
            id: list
            anchors.fill: parent
            controller: search
            resizing: false
            focus: true
            Keys.onDownPressed: search.selectNext()
            Keys.onUpPressed: search.selectPrevious()
            Keys.onRightPressed: search.selectRight()
            Keys.onReturnPressed: search.executeItem(search.selectedItem)
            Keys.onPressed: event => {
                if (event.key === Qt.Key_PageDown)
                    search.selectPageDown(pageRows);
            }
        }
    }

    TestCase {
        when: false
    }

    TestCase {
        id: test
        name: "Launcher"
        when: window.backingWindowVisible
        property int passed: 0
        readonly property real band: LauncherMetrics.sectionBand
        readonly property real pitch: LauncherMetrics.rowHeight + LauncherMetrics.rowGap

        onCompletedChanged: Qt.exit(passed === 9 ? 0 : 1)

        SignalSpy {
            id: menu
            target: list
            signalName: "itemRightClicked"
        }

        function save(name) {
            wait(400);
            if (root.pictures)
                grabImage(window.contentItem).save(root.pictures + "/" + name + ".png");
        }

        function show(mode, query = "", collapsed = false) {
            root.populate(mode, query, collapsed);
            list.forceActiveFocus();
            wait(200);
            verify(list.contentHeight > 0);
        }

        function test_0_markup() {
            show("list", "p");
            save("prefix");
            const before = grabImage(window.contentItem);
            const next = search.sections.map(section => Object.assign({}, section));
            search._applyHighlights(next, "paper");
            search.flatModel = Scorer.flattenSections(next);
            search.sections = next;
            save("retained");
            verify(before.equals(grabImage(window.contentItem)));
            show("list", "paper");
            save("refreshed");
            verify(!before.equals(grabImage(window.contentItem)));
            passed++;
        }

        function test_1_keyboard() {
            show("list", "paper");
            compare(search.selectedItem._hName, "Café &amp; <b>Paper</b> 0");
            compare(search.selectedItem._hSub, "Open <b>paper</b> 0");
            save("match");
            keyClick(Qt.Key_Down);
            compare(search.selectedFlatIndex, 2);
            keyClick(Qt.Key_Return);
            compare(root.executed, "app1");
            save("down");
            keyClick(Qt.Key_PageDown);
            verify(search.selectedFlatIndex > 2);
            save("page");
            const point = list.getSelectedItemPosition();
            verify(point.y >= band && point.y <= list.height - band);
            passed++;
        }

        function test_2_pointer() {
            show("list");
            search.keyboardNavigationActive = true;
            mouseMove(list, 90, band + pitch * 1.5);
            mouseMove(list, 95, band + pitch * 1.5);
            tryCompare(search, "keyboardNavigationActive", false);
            save("hover");
            mouseClick(list, 95, band + pitch * 2.5);
            compare(root.executed, "app2");
            mouseClick(list, 95, band + pitch * 2.5, Qt.RightButton);
            compare(menu.count, 1);
            const [index, item, x, y] = menu.signalArguments[0];
            compare(index, 3);
            compare(item.id, "app2");
            compare(x, 95);
            verify(Math.abs(y - (band + pitch * 2.5)) <= 1);
            passed++;
        }

        function test_3_wheel() {
            show("list");
            mouseWheel(list, 80, 200, 0, -240);
            save("wheel");
            mouseClick(list, 90, band + pitch * 3.5 - 120);
            compare(root.executed, "app3");
            passed++;
        }

        function test_4_grid() {
            show("grid", "Paper");
            keyClick(Qt.Key_Right);
            compare(search.selectedFlatIndex, 2);
            keyClick(Qt.Key_Down);
            compare(search.selectedFlatIndex, 6);
            save("grid");
            const point = list.getSelectedItemPosition();
            mouseClick(list, point.x, point.y);
            compare(root.executed, "app5");
            passed++;
        }

        function test_5_drag() {
            show("grid");
            root.executed = "";
            const y = band + 50;
            mousePress(list, 60, y);
            mouseMove(list, 90, y);
            mouseMove(list, 190, y);
            save("drag");
            mouseRelease(list, 190, y);
            tryVerify(() => root.folder.length === 2);
            compare(root.folder.join(","), "app1,app0");
            compare(root.executed, "");
            passed++;
        }

        function test_6_plugin() {
            show("list", "paper", true);
            save("section");
            mouseClick(list, 75, band * 2 + LauncherMetrics.resultsGap + pitch / 2);
            compare(root.executed, "recent");
            passed++;
        }

        function test_6_release() {
            show("grid");
            root.executed = "";
            root.folder = [];
            const y = band + 50;
            mousePress(list, 60, y);
            wait(Timing.longPress + 100);
            save("held");
            mouseRelease(list, 60, y);
            wait(100);
            compare(root.executed, "");
            mousePress(list, 60, y);
            mouseMove(list, 190, y);
            keyClick(Qt.Key_Escape);
            mouseRelease(list, 190, y);
            wait(100);
            compare(root.folder.length, 0);
            compare(root.executed, "");
            passed++;
        }

        function test_7_modes() {
            show("icons");
            save("icons");
            mouseClick(list, 52, band + 40);
            compare(root.executed, "app0");
            show("tile");
            save("tile");
            mouseClick(list, 190, band + 36);
            compare(root.executed, "app1");
            passed++;
        }
    }
}
