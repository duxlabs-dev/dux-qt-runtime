pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import Quickshell
import qs.Common
import qs.Services
import qs.DCommon.Common as Shared
import qs.Modules.ControlCenter
import qs.Modules.DBar.Widgets
import qs.Modals.DLauncherV2
import "Modals/DLauncherV2/Scorer.js" as Scorer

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

    Controller {
        id: search
        gridColumns: 4
        iconColumns: 5
    }

    FloatingWindow {
        id: window
        implicitWidth: root.sheetContentWidth
        implicitHeight: 540
        color: Theme.surface

        NotificationCenterButton {
            id: button
            editingBar: true
            onClicked: root.action = "notifications"
            onRightClicked: root.action = "duration"
        }

        ResultsList {
            id: list
            anchors.top: button.bottom
            width: parent.width
            height: 240
            controller: search
            resizing: false
            Keys.onDownPressed: search.selectNext()
        }

        ControlCenterContent {
            id: panel
            anchors.top: list.bottom
            width: parent.width
            height: targetImplicitHeight
            host: root
        }
    }

    TestCase { when: false }

    TestCase {
        name: "Shell"
        when: window.backingWindowVisible
        property int passed: 0

        onCompletedChanged: Qt.exit(passed === 3 ? 0 : 1)

        function contains(item, field) {
            if (field in item)
                return true;
            return item.children.some(child => contains(child, field));
        }

        function test_1_together() {
            wait(500);
            SettingsData.controlCenterRows = 0;
            SettingsData.controlCenterWidgets = [
                { id: "settings", w: 1, h: 1, small: true },
                { id: "colorPicker", w: 7, h: 1, page: 1 }
            ];
            const items = ["Paper", "Paint"].map(name => ({
                id: name, name, section: "apps", type: "app", iconType: "material", icon: "book", data: {}
            }));
            const groups = [{ id: "apps", title: "Applications", icon: "apps", items, collapsed: false }];
            search.sectionViewModes = { apps: "list" };
            search.viewModeVersion++;
            search.searchQuery = "pa";
            search._applyHighlights(groups, "pa");
            search.flatModel = Scorer.flattenSections(groups);
            search.sections = groups;
            search.selectIndex(1);
            wait(500);
            verify(list.contentHeight > 0);
            verify(button.width > 0);
            verify(panel.height > 0);
            const native = Quickshell.env("DUX_NATIVE_CHECK_CHILD") === "native";
            compare(contains(list, "keyboard") && "layout" in list, native);
            compare(contains(panel, "glyph") && "needsOriginal" in panel, native);
            compare(contains(button, "muted"), native);
            if (root.pictures)
                grabImage(window.contentItem).save(root.pictures + "/together.png");
            passed++;
        }

        function test_2_button() {
            const x = button.width / 2;
            const y = button.height / 2;
            const before = grabImage(window.contentItem);
            button.hasUnread = true;
            wait(200);
            verify(!before.equals(grabImage(window.contentItem)));
            mouseClick(button, x, y);
            compare(root.action, "notifications");
            mouseClick(button, x, y, Qt.RightButton);
            compare(root.action, "duration");
            const muted = SessionData.doNotDisturb;
            mouseClick(button, x, y, Qt.MiddleButton);
            compare(SessionData.doNotDisturb, !muted);
            mouseClick(button, x, y, Qt.MiddleButton);
            compare(SessionData.doNotDisturb, muted);
            passed++;
        }

        function test_3_focus() {
            list.forceActiveFocus();
            keyClick(Qt.Key_Down);
            compare(search.selectedItem.id, "Paint");
            panel.forceActiveFocus();
            const center = CcMetrics.sheetPadding + CcMetrics.gridRowUnit / 2;
            mouseClick(panel, center, CcMetrics.sheetPadding + CcMetrics.smallRowHeight / 2);
            tryCompare(root, "action", "settings");
            keyClick(Qt.Key_PageDown, Qt.ControlModifier);
            tryCompare(root, "currentPage", 1);
            compare(search.selectedItem.id, "Paint");
            verify(button.hasUnread);
            passed++;
        }
    }
}
