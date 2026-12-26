"""Stage the two widget directories as QML modules. Leave the checkouts untouched."""
import argparse
from urllib.parse import quote
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

SVG = ('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">'
       '<circle cx="16" cy="16" r="15" fill="#58bfc2"/></svg>')

# Keep examples deterministic, including clocks, otherwise empty delegates and hidden surfaces.
SAMPLES = {
    "StyledText": 'text: "Project calendar"',
    "StyledRect": 'width: 156; height: 54; color: "#635a80"',
    "NumericText": 'text: "12:45"',
    "M3WaveProgress": "width: 240; height: 36; value: 0.72; showHandle: true",
    "SettingsRow": 'title: "Default calendar"; subtitle: "Work"',
    "SettingsLinkRow": 'title: "Preferences"',
    "SettingsToggleRow": 'title: "Reminders"',
    "SettingsSliderRow": 'title: "Volume"',
    "Toast": "anchors.fill: parent",
    "DLayer": 'width: 90; height: 48; Rectangle { anchors.fill: parent; radius: 16; color: "teal" }',
    "DListRow": "width: 230",
    "DShapeHero": 'width: 260; height: 120; Text { text: "Agenda" }',
    "DOrganicBlob": 'width: 100; height: 100; fillColor: "#ab89ec"',
    "DTextCursor": "height: 24",
    "SettingsCard": 'title: "Notifications"',
    "SettingsGroup": 'W.SettingsSectionLabel { text: "Alerts" }',
    "StateLayer": "width: 180; height: 44; hovered: true",
    "DCircularImage": 'width: 80; height: 80; imageSource: Qt.resolvedUrl("sample.svg"); ringWidth: 3',
    "SystemLogo": 'useNerdFont: true; nerdFontIcon: "debian"; width: 48; height: 48',
    "EventSelectionBar": "controller: ({count: 2, busy: false})",
    "DAnalogClock": "width: 120; height: 120; hours: 10; minutes: 9; seconds: 30",
    "DBadge": 'text: "24"',
    "DButton": 'text: "Save event"',
    "DFab": 'text: "Create"',
    "DDetailChip": 'label: "Time"; value: "12:45"',
    "DKeycap": 'text: "Ctrl"',
    "DColorSwatch": 'width: 64; height: 64; swatchColor: "#688bfa"',
    "DColorButton": 'swatchColor: "#688bfa"; selected: true',
    "DLinearProgress": "width: 210; value: 0.6",
    "DCircularWavyProgress": "width: 84; height: 84; progress: 0.65; waveSpeed: 0.1",
    "DRingGauge": "width: 80; height: 80; value: 0.67; trackGap: 4; animated: false",
    "DNumberStepper": 'text: "15"',
    "DSparkline": "width: 240; height: 88; values: [5, 3, 10, 4, 7, 2, 8]; maximum: 12",
    "DToggle": 'text: "All day"; checked: true',
    "DSlider": "width: 230; value: 40",
    "DClockFace": 'hours: "10"; minutes: "42"; width: 240; height: 72',
    "DOverlapClockFace": 'hours: "10"; minutes: "42"; digitSize: 64',
    "DClockWidget": 'cfg: ({style: "digital"}); now: new Date(2026, 2, 2, 10, 42, 30); width: 120; height: 120',
    "DPaletteSwatch": 'width: 64; height: 64; secondaryColor: "teal"; tertiaryColor: "gold"',
    "DSpinner": "running: false",
    "DDragHandle": "coordinateItem: surface",
    "DRipple": "cornerRadius: 16; enableRipple: true; Component.onCompleted: trigger(80, 36, true)",
    "DEdgeFade": """width: 200; height: 28
        target: Flickable { parent: surface; y: 28; width: 200; height: 80; clip: true; contentHeight: 180; contentY: 40
            Rectangle { width: 180; height: 140; color: "#78bcb9" }
        }""",
    "DSideFade": """width: 200; height: 80
        view: W.DFlickable { width: 200; height: 80; horizontal: true; contentWidth: 320; contentX: 40 }
        source: Rectangle { parent: surface; width: 200; height: 80; color: "#78bcb9"; layer.enabled: true; visible: false }""",
    "DTopFade": """view: Flickable {
        parent: surface; width: 200; height: 80; clip: true; contentHeight: 180; contentY: 40
        property int fadeLength: 28
        property bool fadeEdges: true
        property bool wheelEnabled: false
        Rectangle { width: 180; height: 140; color: "#78bcb9" }
    }""",
    "DBottomSheet": 'opened: true; title: "Events"; sheetHeight: 100',
    "DSplitter": "height: 120",
    "DSidebarSplitter": 'height: 120; lineColor: "#736e82"',
    "DFlickable": """width: 240; height: 110; contentHeight: 240; clip: true
        Rectangle { width: 220; height: 80; radius: 8; color: "#688bfa" }
        Rectangle { y: 86; width: 220; height: 80; radius: 8; color: "#78bcb9" }""",
    "DReorderList": """width: 200; model: 3
        delegate: Rectangle { required property int index; width: 200; height: 34; radius: 8
            color: index % 2 ? "#71587d" : "#6e91ba"
        }""",
    "SettingsPage": 'W.SettingsSectionLabel { text: "Notifications" } W.SettingsToggleRow { title: "Reminders" }',
    "DScrollbar": """active: true; size: 0.3; position: 0.2
        targetFlickable: Flickable { parent: surface; width: 240; height: 120; contentHeight: 400 }""",
    "DHorizontalScrollbar": """width: 240; active: true; size: 0.3; position: 0.2
        targetFlickable: Flickable { parent: surface; width: 240; height: 120; contentWidth: 800 }""",
    "DPressFeedback": "control: surface",
    "DWindowHandle": "controls: ({})",
    "DWindowHeader": 'width: 280; controls: null; title: "Agenda"',
    "DWindowDragArea": "controls: ({})",
    "WindowCaptureGuard": "targetWindow: ({contentItem: surface})",
    "FloatingWindowControls": "targetWindow: ({minimumSize: Qt.size(80,80), maximumSize: Qt.size(640,480)})",
    "DCard": 'width: 220; height: 100; title: "Events"',
    "DMaterialWallpaper": 'width: 240; height: 120; palette: ({primary: "#bb99ee", surface: "#38263c", secondary: "#88bbcc"})',
    "DMonthGrid": 'width: 280; height: 128; today: new Date(2026, 2, 1); selectedDate: new Date(2026, 2, 4); displayDate: new Date(2026, 2, 2); dayNames: ["M","T","W","T","F","S","S"]',
    "DIconGlyph": 'text: "A"',
    "DIcon": 'name: "A"',
    "DListItem": 'text: "Calendar"; width: 240; height: 48',
    "DButtonGroupSegment": 'text: "Work"; width: 110; height: 36; first: true',
    "DActionButton": 'iconName: "navigate_next"',
    "DIconButton": 'iconName: "add"',
    "DSplitButton": 'text: "Save"',
    "StyledButton": '''text: "Confirm"; width: 120; height: 44; color: "#705482"; border.color: "#b193d5"
        contentItem: W.StyledText { text: "Confirm"; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter }''',
    "DTooltipV2": """id: tip; delay: 0; width: 120; height: 48
        Timer { interval: 60; running: true; onTriggered: tip.show("Today", tip, 0, 0, "right") }""",
    "DTooltipHost": """id: tip; text: "Reminders"; width: 120; height: 48; target: tip
        Timer { interval: 60; running: true; onTriggered: tip.showNow() }""",
    "DMenu": """Component.onCompleted: Qt.callLater(() => openAt(16, 16))
        W.DMenuItem { text: "Rename" } W.DMenuItem { text: "Duplicate" }""",
    "DankOverlayDialog": """title: "Confirm"; supportingText: "Create event?"
        Component.onCompleted: Qt.callLater(() => open())""",
    "EventContextMenu": """targetDay: new Date(2026, 2, 1)
        Component.onCompleted: Qt.callLater(() => openAt(12, 12))""",
    "DMenuItem": 'text: "Rename"; width: 200',
    "DSearchField": 'width: 220; placeholderText: "Search"',
    "DTextField": 'width: 220; text: "Meeting"',
    "DTextEdit": 'width: 220; height: 100; text: "Meeting notes"',
    "DMaterialShape": "width: 90; height: 90",
    "DLoadingIndicator": "running: false; contained: true",
    "DTabBar": 'width: 280; model: [{text: "Day"}, {text: "Week"}, {text: "Month"}]',
    "DOutlinedTextArea": 'width: 240; height: 110; text: "Meeting notes"; label: "Details"',
    "DFilterChips": 'model: ["Work", "Home", "Travel"]; currentIndex: 1',
    "DMenuRows": 'width: 200; W.DMenuItem { text: "Edit" } W.DMenuItem { text: "Delete" }',
    "DNavigationBar": 'width: 280; model: [{text: "Day", icon: "today"}, {text: "Week", icon: "calendar_month"}]; currentIndex: 0',
    "DConfirmDialogContent": 'width: 280; confirmTitle: "Delete event?"; confirmMessage: "This event will be removed."',
    "DTimePicker": "_opened: true",
    "DLocationSearch": 'width: 270; height: 110; currentLocation: "Berlin"',
    "DListView": """width: 260; height: 120; model: 6; delegate: W.DListItem {
        required property int index
        text: "Meeting " + (index + 1); width: 240; height: 44
    }""",
    "DGridView": """width: 280; height: 120; model: 12; cellWidth: 68; cellHeight: 44
        delegate: Rectangle { required property int index; width: 64; height: 40; radius: 8
            color: index % 2 ? "#71587d" : "#6e91ba"
        }""",
    "DHorizontalList": """width: 260; height: 80; model: 5; spacing: 6
        delegate: Rectangle { width: 95; height: 72; radius: 12; color: "#78bcb9" }""",
    "DCarousel": """width: 280; height: 108; model: 6; delegate: W.DCarouselItem {
        Rectangle { anchors.fill: parent; color: "#8294c0" }
    }""",
    "SettingsDropdownRow": 'width: 280; text: "View"; options: ["Day", "Week"]; currentValue: "Week"',
    "DankRecurrencePicker": 'width: 280; startDate: new Date(2026, 2, 1)',
    "DDropdown": 'width: 280; options: ["Day", "Week"]; currentValue: "Day"',
    "WindowBlur": "targetWindow: null",
    "DDialog": 'width: 280; height: 120; title: "Events"; supportingText: "This week"',
    "DButtonGroup": 'model: ["Day", "Week", "Month"]; currentIndex: 1',
    "DListHighlight": "width: 220; height: 44",
    "FocusRing": "visible: true; radius: 16",
    "DCollapsibleSection": 'width: 270; title: "Events"',
    "SettingsSectionLabel": 'text: "Notifications"',
    "EventDragGhost": 'dragging: true; draggedEvent: ({title: "Meeting"}); detail: "10:00"',
    "MergedEventDots": 'event: ({mergedFrom: [{color: "red"}, {color: "blue"}]})',
    "TentativeHatch": 'stripeColor: "#bbaaff"',
    "TimeGridCreateArea": "day: new Date(2026, 2, 2); startHour: 8; hourCount: 6; hourHeight: 20; width: 200; height: 120; anchorSlot: 2; fromSlot: 2; toSlot: 14",
    "DSVGIcon": 'source: Qt.resolvedUrl("sample.svg"); size: 32',
    "CachingImage": f'width: 60; height: 60; imagePath: "data:image/svg+xml,{quote(SVG)}"',
    "AppIconRenderer": 'iconValue: "unicode:A"; iconSize: 28; width: 28; height: 28',
}

# These have no item to capture themselves.
NONVISUAL = {"DBlink", "DColorAnimation", "DReorderGroup", "DShake", "DTone",
             "StyledTextMetrics", "DankSlideDragHandler"}


def stage(ref, tmp):
    common = ref / "dux-qml-common/DCommon"
    calendar = ref / "dux-calendar/quickshell"
    modules = tmp / "imports"
    qs = modules / "qs"
    for folder in ["DCommon/Common", "Common", "Services"]:
        (qs / folder).mkdir(parents=True)
    for folder in ["Quickshell", "Quickshell/Widgets", "Quickshell/Io"]:
        (modules / folder).mkdir()
    (modules / "Quickshell/Region.qml").write_text("""import QtQuick
Item { property real radius; property int intersection }
""")
    (modules / "Quickshell/Intersection.qml").write_text("""pragma Singleton
import QtQuick
QtObject { enum Operation { Intersect } }
""")
    (modules / "Quickshell/PopupWindow.qml").write_text("""import QtQuick
Rectangle { property bool grabFocus }
""")
    (modules / "Quickshell/Io/FileView.qml").write_text('''import QtQuick
QtObject {
    property string path
    property bool printErrors
    signal loaded()
    signal loadFailed()
}
''')
    (modules / "Quickshell/ScriptModel.qml").write_text('''import QtQuick
ListModel {
    property var values: []
    onValuesChanged: {
        clear()
        for (const value of values)
            append({modelData: value})
    }
}
''')
    (modules / "Quickshell/Quickshell.qml").write_text('''pragma Singleton
import QtQuick
QtObject { property string clipboardText: "" }
''')
    (qs / "DCommon/Common/SpringSolver.qml").write_text('''pragma Singleton
import QtQuick
import "SpringMath.js" as SpringMath
QtObject {
    function frameCoefficients(stiffness, damping, mass, dt) {
        return SpringMath.coefficients(stiffness, damping, mass, dt)
    }
}
''')
    (qs / "DCommon/Common/Compositor.qml").write_text('''pragma Singleton
import QtQuick
QtObject { property string desktop: ""; property bool supportsMinimize: false }
''')
    (modules / "Quickshell/Singleton.qml").write_text("import QtQuick\nItem {}\n")
    (qs / "Services/DankCalService.qml").write_text("pragma Singleton\nimport QtQuick\nQtObject { signal eventsUpdated(); function eventKey(event) {return event.title} function eventsForDay(day) { return [] } }\n")
    (qs / "DCommon/assets").symlink_to((common / "assets").resolve(), target_is_directory=True)
    (modules / "Quickshell/Widgets/ClippingRectangle.qml").write_text(
        "import QtQuick\nRectangle { clip: true }\n")
    (modules / "Quickshell/Widgets/IconImage.qml").write_text(
        "import QtQuick\nImage { id: image; property int implicitSize; property real actualSize: Math.min(width, height); readonly property Image backer: image }\n")
    (tmp / "sample.svg").write_text(SVG)
    (qs / "DCommon/Common/Paths.qml").write_text('''pragma Singleton
import QtQuick
QtObject {
    function iconSourceSize(url, size, scale, zoom) { return Math.ceil(size * scale * zoom) }
    function expandTilde(path) { return path }
    function themeIconUrl(icon) { return "" }
    function iconLoadSize(url, size, scale) { return Math.ceil(size * scale) }
    property url imagecache: Qt.resolvedUrl("cache")
    function stringify(path) { return path.toString() }
}
''')
    (qs / "DCommon/Common/Proc.qml").write_text('''pragma Singleton
import QtQuick
QtObject { function runCommand(owner, command, callback) {} }
''')
    (qs / "DCommon/Common/Host.qml").write_text('''pragma Singleton
import QtQuick
QtObject {
    property bool ownWindowDecorations: true
    property var settingsSearch: null
}
''')
    (qs / "Common/SettingsData.qml").write_text('''pragma Singleton
import QtQuick
QtObject {
    property var locale: Qt.locale("en_US")
    property int effectiveFirstDayOfWeek: 1
    function formatDate(date, format) { return Qt.formatDate(date, format) }
    function formatTime(date) { return Qt.formatTime(date, "hh:mm") }
    function dayName(day) { return ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][day] }
}
''')
    (qs / "Services/ToastService.qml").write_text('''pragma Singleton
import QtQuick
QtObject {
    property bool active: true
    property string message: "Event created"
    property string actionLabel: ""
}
''')
    for folder in ["Settings", "Widgets", "Shaders"]:
        shutil.copytree(common / folder, qs / "DCommon" / folder)
    shutil.copytree(calendar / "Widgets", qs / "Widgets")
    for source, dest in [(common, qs / "DCommon"), (calendar, qs)]:
        for path in (source / "Common").glob("*.js"):
            shutil.copy(path, dest / "Common")
    for name in ["DAnim", "DColorAnim", "SpringMotion", "PressBounce", "ElevationShadow",
                 "Timing", "TimingTokens", "Appearance", "Style", "Fonts"]:
        shutil.copy(common / f"Common/{name}.qml", qs / "DCommon/Common")
    shutil.copy(calendar / "Common/Timing.qml", qs / "Common")
    for name in ["Common", "DCommon/Common"]:
        (qs / name / "I18n.qml").write_text('''pragma Singleton
import QtQuick
QtObject {
    property bool isRtl: false
    function tr(text, context) { return text }
}
''')
    (qs / "Common/Theme.qml").write_text('''pragma Singleton
import QtQuick
import qs.DCommon.Common
QtObject {
    property var expressiveCurves: Style.expressiveCurves
    property var expressiveDurations: Style.expressiveDurations
    property int fieldHeightLarge: 48
    property int buttonHeightM: 44
    property int minimumTouchTargetSize: 40
    property int iconButtonSize: Style.iconButtonSize
    property int outlineWidthFocused: Style.outlineWidthFocused
    property int cornerRadiusM: Style.cornerRadiusM
    property string fontFamily: Style.fontFamily
    property color primarySelected: Style.selectedContainer
    property color primaryText: Style.primaryText
    property color secondaryContainer: Style.secondaryContainer
    property color onSecondaryContainer: Style.onSecondaryContainer
    function fullRadius(width, height) { return Style.fullRadius(width, height) }
    property int iconSizeMedium: 18
    property int iconSize: 20
    property int cornerRadiusXL: 20
    property int spacingXXS: 2
    property int outlineWidth: 1
    property color outlineVariant: Style.outlineVariant
    property color surfaceVariantText: Style.onSurfaceVariant
    property color error: Style.error
    property int buttonHeightXS: 30
    property int cornerRadiusXS: 4
    property color inverseSurface: Style.inverseSurface
    property color inverseOnSurface: Style.inverseOnSurface
    property color primary: Style.primary
    property color surface: Style.surface
    property color surfaceText: Style.surfaceText
    property color chipSurface: Style.chipSurface
    property int spacingXS: 4
    property int spacingS: 8
    property int spacingM: 12
    property int spacingL: 16
    property int cornerRadiusS: 8
    property int fontSizeSmall: 12
    property int fontSizeMedium: 14
    property int fontWeightMedium: 500
    property bool animationsEnabled: false
    function withAlpha(color, alpha) { return Style.withAlpha(color, alpha) }
}
''')
    for folder in [modules / name for name in (
            "qs/DCommon/Common", "qs/DCommon/Widgets", "qs/DCommon/Settings", "qs/Common",
            "qs/Services", "qs/Widgets", "Quickshell", "Quickshell/Widgets", "Quickshell/Io")]:
        lines = ["module " + ".".join(folder.relative_to(modules).parts)]
        for doc in sorted(folder.glob("*.qml")):
            prefix = "singleton " if "pragma Singleton" in doc.read_text() else ""
            lines.append(f"{prefix}{doc.stem} 1.0 {doc.name}")
        (folder / "qmldir").write_text("\n".join(lines) + "\n")
    return modules


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", type=Path, default=Path.home() / "dux-rune/ref")
    parser.add_argument("names", nargs="*")
    parser.add_argument("--out", default="pixels")
    parser.add_argument("--scale", choices=["1", "2"])
    parser.add_argument("--wait", default="500")
    parser.add_argument("--renderer")
    args = parser.parse_args()
    extra = ["--widget-stubs", "--out", args.out, "--wait", args.wait]
    if args.scale:
        extra += ["--scale", args.scale]
    if args.renderer:
        extra += ["--renderer", args.renderer]
    with tempfile.TemporaryDirectory() as work:
        tmp = Path(work)
        imports = stage(args.ref, tmp)
        cases = []
        for uri in ["qs.DCommon.Widgets", "qs.Widgets"]:
            for doc in sorted(imports.joinpath(*uri.split(".")).glob("*.qml")):
                name = doc.stem
                if name in NONVISUAL or args.names and name not in args.names:
                    continue
                case = tmp / f"{name}.qml"
                case.write_text(f'''import QtQuick
import {uri} as W
Rectangle {{
    width: {560 if name == "EventSelectionBar" else 400 if name == "DTimePicker" else 320}
    height: {600 if name == "DTimePicker" else 160}
    color: "#141218"
    Item {{
        id: surface
        anchors.fill: parent
        anchors.margins: 16
        W.{name} {{ {SAMPLES.get(name, "")} }}
    }}
}}
''')
                cases.append(case)
        if not cases:
            parser.error("no matching widget")
        return subprocess.call([sys.executable, Path(__file__).with_name("compare.py"),
                                "-I", imports, *extra, *cases])


if __name__ == "__main__":
    sys.exit(main())
