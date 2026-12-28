pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import Quickshell
import qs.Common
import qs.Services
import qs.DCommon.Common as Shared
import qs.Modules.ControlCenter

ShellRoot {
    id: root

    readonly property string pictures: Quickshell.env("CHECK_PICTURES")
    readonly property int gridColumns: 7
    readonly property real sheetContentWidth: CcMetrics.sheetWidthFor(gridColumns)
    readonly property real availableHeight: 640
    readonly property real maxPopupHeight: availableHeight
    readonly property var transientSurfaceTracker: null
    readonly property bool powerMenuOpen: false
    readonly property bool shouldBeVisible: true
    readonly property bool dockFits: false
    readonly property bool editRoomShown: false
    readonly property bool stripAbove: false
    property int currentPage: 0
    property string expandedSection: ""
    property bool editMode: false
    property string action: ""

    function close() { action = "close"; }
    function openSettings() { action = "settings"; }
    function openColorPicker() { action = "color"; }
    function openScreenshot(mode) { action = mode; }
    function collapseAll() { expandedSection = ""; }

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

    function alignedXFor(width) { return 0; }
    function alignedYFor(height) { return 0; }
    function resizeYFor(height) { return 0; }

    function actionIn(item) {
        if (item.glyph === "settings" && item.title)
            return item;
        for (const child of item.children) {
            const found = actionIn(child);
            if (found)
                return found;
        }
        return null;
    }

    function configure() {
        SettingsData.controlCenterRows = 0;
        SettingsData.controlCenterWidgets = [
            { id: "settings", w: 1, h: 1, small: true },
            { id: "screenshot", w: 6, h: 1 },
            { id: "edit", w: 1, h: 1, small: true },
            { id: "colorPicker", w: 7, h: 1, page: 1 }
        ];
    }

    FloatingWindow {
        id: window

        implicitWidth: root.sheetContentWidth
        implicitHeight: 420
        color: Theme.surface

        ControlCenterContent {
            id: panel

            host: root
            width: parent.width
            height: targetImplicitHeight
        }
    }

    TestCase { when: false }

    TestCase {
        name: "ControlCenter"
        when: window.backingWindowVisible
        property int passed: 0
        readonly property real unit: CcMetrics.gridRowUnit
        readonly property real center: CcMetrics.sheetPadding + unit / 2

        onCompletedChanged: Qt.exit(passed === 6 ? 0 : 1)

        function save(name) {
            wait(500);
            if (root.pictures)
                grabImage(window.contentItem).save(root.pictures + "/" + name + ".png");
        }

        function test_1_actions() {
            wait(500);
            root.configure();
            save("first");
            compare(panel.height, CcMetrics.gridVerticalPadding + unit + CcMetrics.gridGap + CcMetrics.smallRowHeight);
            if ("needsOriginal" in panel)
                verify(root.actionIn(panel) !== null);
            panel.forceActiveFocus();
            keyClick(Qt.Key_Tab);
            keyClick(Qt.Key_Return);
            tryCompare(root, "action", "settings");
            root.action = "";
            mouseClick(panel, center, center);
            tryCompare(root, "action", "settings");
            mouseClick(panel, center + unit + CcMetrics.gridGap, center);
            tryCompare(root, "action", "region");
            passed++;
        }

        function test_2_pages() {
            mouseClick(panel, panel.width / 2 + CcMetrics.pageDotActiveWidth / 2, panel.height - CcMetrics.pageFooterHeight / 2);
            tryCompare(root, "currentPage", 1);
            save("second");
            mouseClick(panel, panel.width / 2, center);
            tryCompare(root, "action", "color");
            keyClick(Qt.Key_PageUp, Qt.ControlModifier);
            tryCompare(root, "currentPage", 0);
            save("back");
            passed++;
        }

        function test_3_reopen() {
            keyClick(Qt.Key_PageDown, Qt.ControlModifier);
            tryCompare(root, "currentPage", 1);
            wait(500);
            window.visible = false;
            wait(150);
            window.visible = true;
            save("reopened");
            compare(root.currentPage, 1);
            root.action = "";
            mouseClick(panel, panel.width / 2, center);
            tryCompare(root, "action", "color");
            keyClick(Qt.Key_PageUp, Qt.ControlModifier);
            tryCompare(root, "currentPage", 0);
            wait(500);
            passed++;
        }

        function test_4_positions() {
            SettingsData.controlCenterWidgets = SettingsData.controlCenterWidgets.map((tile, i) => {
                if (i > 1)
                    return tile;
                return Object.assign({}, tile, { row: 0, col: i ? 0 : 6 });
            });
            save("placed");
            root.action = "";
            mouseClick(panel, panel.width - center, center);
            tryCompare(root, "action", "settings");
            root.configure();
            wait(500);
            passed++;
        }

        function test_5_details() {
            mouseClick(panel, panel.width / 2, center);
            tryCompare(root, "expandedSection", "screenshot");
            save("details");
            verify(panel.height > 2 * unit + CcMetrics.gridVerticalPadding);
            keyClick(Qt.Key_Escape);
            tryCompare(root, "expandedSection", "");
            wait(600);
            passed++;
        }

        function test_6_edit() {
            keyClick(Qt.Key_F2);
            tryCompare(root, "editMode", true);
            save("editing");
            keyClick(Qt.Key_Escape);
            tryCompare(root, "editMode", false);
            compare(SettingsData.controlCenterWidgets.length, 4);
            keyClick(Qt.Key_Escape);
            tryCompare(root, "action", "close");
            passed++;
        }
    }
}
