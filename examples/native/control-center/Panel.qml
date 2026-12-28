pragma ComponentBehavior: Bound

import QtQuick
import Companion
import qs.Common
import qs.Services
import qs.DCommon.Widgets
import qs.Modules.ControlCenter
import qs.Modules.ControlCenter.Components
import qs.Modules.ControlCenter.Models
import "root:/Modules/ControlCenter/utils/widgets.js" as Widgets
import "root:/Modules/ControlCenter/utils/sections.js" as Sections

FocusScope {
    id: root

    required property var host
    readonly property var widgets: SettingsData.controlCenterWidgets ?? []
    readonly property bool audioPage: ["audioInput", "audioOutput"].includes(host.expandedSection)
    readonly property bool needsOriginal: host.editMode || audioPage || SettingsData.controlCenterRows > 0
        || widgets.some(w => w.id === "quickTiles" || w.page > widgets.length || (w.h ?? 1) !== 1
            || (Widgets.isSliderWidget(w.id) && Math.min(w.w ?? 3.5, host.gridColumns) < 2))
    property bool ready: false
    readonly property bool panelResizing: panel.item?.panelResizing ?? false
    readonly property bool widgetPopoverOpen: panel.item?.widgetPopoverOpen ?? false
    readonly property Item dockedBlurItem: panel.item?.dockedBlurItem ?? null
    readonly property real surfaceRadius: panel.item?.surfaceRadius ?? Theme.windowRadius
    readonly property real targetImplicitHeight: panel.item?.targetImplicitHeight ?? CcMetrics.minHeight

    implicitHeight: targetImplicitHeight
    focus: true
    onNeedsOriginalChanged: if (ready && needsOriginal) Qt.callLater(openOriginal)
    Component.onCompleted: {
        ready = true;
        if (needsOriginal)
            openOriginal();
        else
            panel.sourceComponent = pages;
    }

    function openOriginal() {
        if (panel.source.toString() === "")
            panel.setSource("ControlCenterContent.qml?original", { host });
    }

    Loader {
        id: panel

        anchors.fill: parent
        focus: true
        onLoaded: if (root.activeFocus) item.forceActiveFocus()
    }

    Component {
        id: pages

        FocusScope {
            id: content

            readonly property int columns: root.host.gridColumns ?? CcMetrics.gridColumns
            readonly property real innerWidth: (root.host.sheetContentWidth ?? CcMetrics.sheetWidthFor(columns)) - 2 * CcMetrics.sheetPadding
            readonly property var tiles: collect()
            onTilesChanged: {
                if (ready && !tiles.some(tile => tile.data.id === Widgets.EDIT_ID))
                    Qt.callLater(Widgets.ensureEditButton);
            }
            readonly property var layout: grid.arrange(tiles, columns, innerWidth, CcMetrics.gridGap, CcMetrics.smallRowHeight, I18n.isRtl)
            readonly property real targetImplicitHeight: Math.max(layout.height, bandBase + details.targetHeight) + CcMetrics.gridVerticalPadding
            readonly property string section: root.audioPage ? "" : root.host.expandedSection ?? ""
            readonly property real bandBase: layout.pages[bandPage]?.height ?? 0
            readonly property var bandCells: layout.pages[bandPage]?.cells ?? []
            readonly property real cut: {
                if (!details.shownSection)
                    return bandBase;
                const id = Sections.normalizedSection(details.shownSection);
                const anchor = bandCells.find(cell => Sections.sectionFor(tiles[cell.tile].data) === id);
                return anchor ? anchor.y + anchor.h : bandBase;
            }
            property int bandPage: 0
            property Item returnFocus: null
            readonly property bool live: Window.window?.visible ?? false
            readonly property bool opened: root.host.shouldBeVisible
            property bool ready: false

            focus: true
            LayoutMirroring.enabled: I18n.isRtl
            LayoutMirroring.childrenInherit: true

            function collect() {
                const result = [];
                const widgets = root.widgets;
                for (let i = 0; i < widgets.length; i++) {
                    const data = widgets[i];
                    if (!catalog.isTileShown(data))
                        continue;
                    const size = Widgets.clampSize(data, Infinity);
                    const placed = !Widgets.isUnplaced(data);
                    for (const twin of placed ? [] : [widgets[i + 1], widgets[i - 1]]) {
                        if (!twin || Widgets.isShown(twin) || !Widgets.isUnplaced(twin) || (twin.page ?? 0) !== (data.page ?? 0))
                            continue;
                        if (Widgets.clampSize(twin, Infinity).w === size.w) {
                            size.w *= 2;
                            break;
                        }
                    }
                    const w = Math.min(columns, size.w);
                    const page = Number.isInteger(data.page) && data.page > 0 && data.page <= widgets.length ? data.page : 0;
                    result.push({ data, saved: i, w, page, small: Widgets.isSmall(data, 1),
                        placed, col: data.col, row: data.row });
                }
                return result;
            }

            function followSection() {
                if (!section)
                    return;
                const tile = tiles.find(tile => Sections.sectionFor(tile.data) === Sections.normalizedSection(section));
                bandPage = tile?.page ?? pager.currentIndex;
                if (pager.currentIndex !== bandPage)
                    pager.goTo(bandPage, false);
            }

            function goBack() {
                if (!details.dismissTransient())
                    root.host.collapseAll();
            }

            function handleEscape() {
                if (section) {
                    goBack();
                    return;
                }
                root.host.close();
            }

            function power() {
                const host = root.host;
                const loader = host.powerMenuModalLoader;
                if (!loader)
                    return;
                loader.active = true;
                loader.item?.openFromControlCenter(Qt.rect(host.alignedX, host.alignedY, host.popupWidth, host.popupHeight), host.screen);
            }

            function activate(id) {
                switch (id) {
                case "edit":
                    root.host.editMode = true;
                    break;
                case "settings":
                    root.host.openSettings();
                    break;
                case "lock":
                    root.host.close();
                    root.host.lockRequested();
                    break;
                case "power":
                    power();
                    break;
                }
            }

            onSectionChanged: if (ready) followSection()
            Component.onCompleted: {
                Widgets.ensureEditButton();
                pager.goTo(root.host.currentPage ?? 0, false);
                followSection();
                ready = true;
            }

            Ref { service: AudioService; active: content.live }
            Ref { service: BatteryService; active: content.live }
            PanelGrid { id: grid }
            WidgetModel { id: catalog; columns: content.columns }

            Keys.onEscapePressed: handleEscape()
            Shortcut { context: Qt.WindowShortcut; enabled: content.opened; sequence: "Escape"; onActivated: content.handleEscape() }
            Shortcut { context: Qt.WindowShortcut; enabled: content.opened && !content.section; sequences: ["F2", "Ctrl+E"]; onActivated: root.host.editMode = true }
            Shortcut { context: Qt.WindowShortcut; enabled: content.opened && pager.count > 1 && pager.swipeEnabled; sequence: "Ctrl+PgUp"; onActivated: pager.goTo(pager.currentIndex - 1) }
            Shortcut { context: Qt.WindowShortcut; enabled: content.opened && pager.count > 1 && pager.swipeEnabled; sequence: "Ctrl+PgDown"; onActivated: pager.goTo(pager.currentIndex + 1) }

            DFlickable {
                id: scroll

                width: parent.width
                height: parent.height - CcMetrics.pageFooterHeight
                contentWidth: width
                contentHeight: Math.max(height, Math.max(content.layout.height, content.bandBase + details.height) + CcMetrics.sheetPadding)
                clip: interactive
                interactive: contentHeight > height
                onInteractiveChanged: if (!interactive) contentY = 0
                wheelEnabled: interactive
                fadeEdges: interactive

                MouseArea {
                    width: scroll.width
                    height: scroll.contentHeight
                    acceptedButtons: Qt.RightButton
                    enabled: content.opened && !content.section && !pager.moving && !root.host.powerMenuOpen
                    onPressed: mouse => {
                        const point = mapToItem(pager, mouse.x, mouse.y);
                        mouse.accepted = !pager.currentItem?.cells.some(cell => point.x >= cell.x && point.x < cell.x + cell.w
                            && point.y >= cell.y && point.y < cell.y + cell.h && content.tiles[cell.tile].data.id !== Widgets.SPACER_ID);
                    }
                    onClicked: root.host.editMode = true
                }

                CcPager {
                    id: pager

                    x: CcMetrics.sheetPadding
                    y: x
                    width: content.innerWidth
                    height: scroll.contentHeight - y
                    gutter: x
                    count: content.layout.pages.length
                    swipeEnabled: !details.shownSection
                    onCurrentIndexChanged: {
                        root.host.currentPage = currentIndex;
                        if (content.section && currentIndex !== content.bandPage)
                            root.host.collapseAll();
                        for (const page of items) {
                            if (page.activeFocus && page !== currentItem)
                                dots.forceActiveFocus();
                        }
                    }

                    delegate: FocusScope {
                        id: page

                        required property int index
                        readonly property var cells: content.layout.pages[index]?.cells ?? []
                        readonly property bool shown: content.ready && width > 0 && pager.pageShown(index)
                        property bool populated: false
                        readonly property bool live: content.live && shown
                        readonly property bool editMode: false
                        readonly property var model: catalog
                        readonly property bool tapToClose: root.host.headerTogglesClose ?? false
                        readonly property string screenName: root.host.triggerScreen?.name ?? ""
                        property int revision: 0
                        readonly property var runningToplevels: {
                            void revision;
                            const all = CompositorService.sortedToplevels ?? [];
                            const here = CompositorService.filterCurrentWorkspace(all, screenName) ?? [];
                            return here.concat(all.filter(item => !here.includes(item)));
                        }

                        height: pager.height
                        onShownChanged: if (shown) populated = true
                        Connections {
                            target: CompositorService
                            function onToplevelsChanged() { page.revision++; }
                        }

                        function expandClicked(data) {
                            const next = Sections.sectionFor(data);
                            if (Sections.normalizedSection(content.section) === next) {
                                content.goBack();
                                return;
                            }
                            if (!content.section)
                                content.returnFocus = Window.activeFocusItem;
                            root.host.expandedSection = next;
                        }
                        function closeRequested() { root.host.close(); }
                        function accountsRequested() { root.host.openAccounts(); }
                        function screenshotRequested(mode) { root.host.openScreenshot(mode); }
                        function colorPickerRequested() { root.host.openColorPicker(); }
                        function editRequested() { content.activate("edit"); }
                        function lockRequested() { content.activate("lock"); }
                        function powerRequested() { content.activate("power"); }
                        function settingsRequested() { content.activate("settings"); }

                        Repeater {
                            model: page.populated ? page.cells.length : 0

                            Loader {
                                id: slot

                                required property int index
                                readonly property var cell: page.cells[index]
                                readonly property var tile: content.tiles[cell.tile]
                                readonly property string action: tile.data.id
                                readonly property bool compact: tile.w <= 2

                                x: cell.x
                                y: cell.y + (page.index === content.bandPage && cell.y >= content.cut ? details.height : 0)
                                width: cell.w
                                height: cell.h
                                sourceComponent: compact && Widgets.BUTTON_IDS.includes(action) ? button : widget

                                Component {
                                    id: widget

                                    CcTileLoader {
                                        grid: page
                                        widgetData: slot.tile.data
                                        savedIndex: slot.tile.saved
                                        columns: slot.tile.w
                                        compact: slot.compact
                                        small: slot.tile.small
                                    }
                                }

                                Component {
                                    id: button

                                    Item {
                                        PanelAction {
                                            id: actionButton

                                            readonly property var definition: catalog.getWidgetForId(slot.action)

                                            anchors.centerIn: parent
                                            width: parent.width
                                            height: slot.tile.small ? Math.min(parent.height, CcMetrics.iconBoxSize) : parent.height
                                            activeFocusOnTab: true
                                            theme: Theme
                                            glyph: definition.icon
                                            title: definition.text
                                            radius: CcMetrics.pillRadius(width, height)
                                            iconSize: slot.tile.small ? CcMetrics.iconBoxIconSize : CcMetrics.tileIconSize
                                            background: CcMetrics.tileInactiveColor
                                            foreground: slot.action === "power" ? Theme.error : CcMetrics.tileInactiveContent
                                            outline: Theme.outlineMedium
                                            stroke: Theme.layerOutlineWidth
                                            hover: Theme.stateLayerHover
                                            pressed: Theme.stateLayerPressed
                                            onActivated: content.activate(slot.action)
                                            onHelped: text => {
                                                tip.text = text;
                                                if (text)
                                                    tip.showNow();
                                            }
                                        }

                                        DTooltipHost {
                                            id: tip
                                            target: actionButton
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                CcDetailBand {
                    id: details

                    x: visible ? pager.x + pager.logical(content.bandPage - pager.position) * pager.stride : pager.x
                    y: pager.y + content.cut
                    width: pager.width
                    section: content.section
                    model: catalog
                    maximumHeight: (root.host.availableHeight ?? CcMetrics.fallbackScreenHeight) - CcMetrics.gridVerticalPadding - (root.host.editRoom ?? 0) - content.bandBase
                    screenName: root.host.triggerScreen?.name ?? ""
                    screenModel: root.host.triggerScreen?.model ?? ""
                    transientSurfaceTracker: root.host.transientSurfaceTracker ?? null
                    runningToplevels: pager.items[content.bandPage]?.runningToplevels ?? []
                    onCloseRequested: root.host.close()
                    onBackRequested: content.goBack()
                    onCollapseRequested: root.host.collapseAll()
                    onScreenshotRequested: (mode, keepOpen) => root.host.openScreenshot(mode, keepOpen)
                    function reveal() {
                        if (section && !transitioning && scroll.interactive)
                            scroll.revealRange(y, y + height);
                    }
                    onHeightChanged: reveal()
                    onTransitioningChanged: reveal()
                    onDismissed: {
                        const target = content.returnFocus;
                        content.returnFocus = null;
                        if (target?.visible && target.enabled)
                            target.forceActiveFocus();
                        else
                            content.forceActiveFocus();
                    }
                }
            }

            CcPageDots {
                id: dots

                x: pager.x
                y: scroll.height
                width: pager.width
                count: pager.count
                currentIndex: pager.currentIndex
                position: pager.position
                onPageRequested: index => pager.goTo(index)

                MouseArea {
                    anchors.fill: parent
                    enabled: pager.swipeEnabled
                    acceptedButtons: Qt.NoButton
                    cursorShape: undefined
                    onWheel: event => pager.wheelBy(event)
                }
            }
        }
    }
}
