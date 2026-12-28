pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Companion
import qs.Common
import qs.DCommon.Common as Shared
import qs.DCommon.Widgets
import qs.Modals.DLauncherV2
import qs.Modals.DLauncherV2.Components

Item {
    id: root

    required property bool resizing
    property var controller
    property var keyForwardTargets: []
    property Item focusReturnTarget
    property bool leadingSectionHeaderAtBottom: false
    property bool showEmptyState: true
    property var transientSurfaceTracker
    property real availableHeight: 0
    property int gridColumns: controller?.gridColumns ?? 4
    readonly property int iconColumns: controller?.iconColumns ?? 0
    readonly property int selected: controller?.selectedFlatIndex ?? -1
    readonly property int version: controller?.viewModeVersion ?? 0
    readonly property real pitch: LauncherMetrics.rowHeight + LauncherMetrics.rowGap
    readonly property real band: LauncherMetrics.sectionBand
    readonly property real inset: leadingSectionHeaderAtBottom ? band : 0
    readonly property int pageRows: Math.max(1, Math.floor((height - LauncherMetrics.fadeLength) / pitch))
    readonly property real contentHeight: original.item?.contentHeight ?? layout.extent
    readonly property real fittedHeight: original.item?.fittedHeight ?? fitted()
    readonly property var folderPopup: original.item?.folderPopup ?? null
    readonly property var layout: arrange()
    readonly property var groups: layout.groups
    readonly property var current: cell(selected)
    property int held: -1
    property point grab: Qt.point(0, 0)
    property bool suppressClick: false
    property int lifted: -1
    property int targetIndex: -1
    property point pointer: Qt.point(0, 0)
    property string expanded: ""

    signal itemRightClicked(int index, var item, real mouseX, real mouseY)

    function arrange() {
        const sections = controller?.sections ?? [];
        const fallback = { groups: [], extent: 0, original: true };
        if (!sections.length || I18n.isRtl || controller.searchMode === "dmenu" || controller.activeFolderId)
            return fallback;
        void [version, gridColumns, iconColumns];
        const space = (availableHeight || height) - band - LauncherMetrics.fadeLength;
        const groups = [];
        let y = 0;
        for (const section of sections) {
            const mode = controller.getSectionViewMode(section.id);
            if (!["list", "grid", "icons"].includes(mode) || ["browse_plugins", "clipboard", "files", "folders"].includes(section.id))
                return fallback;
            if (section.items.some(entry => entry.type === "folder" || entry.data?.imageUrl || entry.data?.imagePath))
                return fallback;
            const grid = mode !== "list";
            const bare = mode === "icons";
            const columns = grid ? Math.max(1, controller.getGridColumns(section.id)) : 1;
            const cellWidth = Math.floor(width / columns);
            const tileWidth = cellWidth - LauncherMetrics.tileGap;
            let step = pitch;
            let icon = LauncherMetrics.iconSize;
            if (bare) {
                step = LauncherMetrics.iconsCellHeight;
                icon = Math.min(LauncherMetrics.iconsIconSize, tileWidth - Theme.spacingS * 2);
            } else if (grid) {
                step = cellWidth + LauncherMetrics.tileLabelHeight;
                icon = Math.round(Math.min(LauncherMetrics.gridIconSize, Math.max(Theme.iconSizeLarge, tileWidth * Theme.launcherImageRatio)));
                if (space > 0) {
                    const goal = Math.max(step * LauncherMetrics.gridDensityScale, Math.min(step, LauncherMetrics.tileMinHeight));
                    step = space / Math.max(1, Math.round(space / goal));
                }
            }
            const count = section.collapsed ? 0 : section.items.length;
            const lead = groups.length ? band + LauncherMetrics.resultsGap : band - inset;
            const start = y + lead;
            y = start + Math.ceil(count / columns) * step;
            groups.push({ section, mode, grid, bare, columns, cellWidth, count, icon, lead, start,
                first: section.flatStartIndex, pitch: step, end: y });
        }
        return { groups, extent: y, original: false };
    }

    function fitted() {
        const heightLimit = availableHeight - inset;
        if (layout.extent <= heightLimit + 1)
            return availableHeight;
        const limit = heightLimit - LauncherMetrics.fadeLength;
        let bottom = 0;
        for (const g of groups) {
            if (g.start > limit + 1)
                break;
            bottom = Math.min(g.end, g.start + Math.floor((limit + 1 - g.start) / g.pitch) * g.pitch);
        }
        return bottom > 0 ? inset + Math.min(heightLimit, bottom + LauncherMetrics.fadeLength) : availableHeight;
    }

    function cell(index) {
        const g = groups.find(group => index >= group.first && index < group.first + group.count);
        if (!g)
            return null;
        const offset = index - g.first;
        return Qt.rect(offset % g.columns * g.cellWidth, g.start + Math.floor(offset / g.columns) * g.pitch, g.cellWidth, g.pitch);
    }

    function getSelectedItemPosition() {
        if (original.item)
            return original.item.getSelectedItemPosition();
        if (!current)
            return mapToItem(null, width / 2, height / 2);
        const y = current.y + current.height / 2 - scroll.contentY;
        return mapToItem(null, current.x + current.width / 2, Math.max(band, Math.min(height - band, y)));
    }

    function handleExpandedKey(event) {
        return original.item?.handleExpandedKey(event) ?? false;
    }

    function resetScroll() {
        scroll.contentY = 0;
        original.item?.resetScroll();
    }

    function ensureVisible(index) {
        if (original.item)
            return original.item.ensureVisible(index);
        const r = cell(index);
        if (r)
            scroll.revealRange(r.y, r.y + r.height);
    }

    function revealExpandedSection(id) {
        const g = groups.find(group => group.section.id === id);
        if (g)
            scroll.contentY = Math.min(Math.max(0, contentHeight - scroll.height), Math.max(0, g.start - band));
    }

    onSelectedChanged: if (controller?.keyboardNavigationActive) reveal.restart()
    onVisibleChanged: if (!visible) drop(true)
    onLayoutChanged: {
        drop(true);
        reveal.restart();
    }

    Connections {
        target: root.controller
        function onSearchQueryChanged() { scroll.contentY = 0; }
        function onSectionExpanded(sectionId) {
            root.expanded = sectionId;
            reveal.restart();
        }
    }

    Timer {
        id: reveal
        interval: 0
        onTriggered: {
            if (root.layout.original)
                return;
            if (root.expanded) {
                root.revealExpandedSection(root.expanded);
                root.expanded = "";
                return;
            }
            if (root.controller.keyboardNavigationActive)
                root.ensureVisible(root.selected);
            scroll.contentY = Math.min(scroll.contentY, Math.max(0, scroll.contentHeight - scroll.height));
        }
    }

    Loader {
        id: original
        anchors.fill: parent
        active: root.layout.original && !!root.controller
        sourceComponent: OriginalResults {
            controller: root.controller
            resizing: root.resizing
            availableHeight: root.availableHeight
            gridColumns: root.gridColumns
            leadingSectionHeaderAtBottom: root.leadingSectionHeaderAtBottom
            showEmptyState: root.showEmptyState
            keyForwardTargets: root.keyForwardTargets
            focusReturnTarget: root.focusReturnTarget
            transientSurfaceTracker: root.transientSurfaceTracker
            onItemRightClicked: (index, item, x, y) => root.itemRightClicked(index, item, x, y)
            Component.onCompleted: if (controller?.sections?.length) _rebuildVisualModel()
        }
    }

    component Heading: SectionHeader {
        required property var group
        width: root.width
        section: group?.section ?? null
        controller: root.controller
        focusReturnTarget: root.focusReturnTarget
        transientSurfaceTracker: root.transientSurfaceTracker
        viewMode: group?.mode ?? "list"
        canCollapse: !!section && controller.canCollapseSection(section.id)
        canChangeViewMode: !!section && controller.canChangeSectionViewMode(section.id)
        onRightClicked: (x, y) => root.itemRightClicked(-1, { type: "live_section", data: section }, x, y)
    }

    Item {
        id: clipper
        visible: !root.layout.original
        anchors.fill: parent
        anchors.topMargin: sticky.visible ? root.band : 0
        anchors.bottomMargin: root.inset
        clip: true

        DFlickable {
            id: scroll
            width: parent.width
            y: -clipper.anchors.topMargin
            height: root.height - root.inset
            contentHeight: root.layout.extent
            contentWidth: width
            clip: true
            fadeEdges: !sticky.visible
            revealInsetTop: clipper.anchors.topMargin + fadeInset
            interactive: root.lifted < 0
            verticalScrollBar.topMargin: root.band

            Results {
                id: rows
                width: scroll.width
                height: scroll.height
                y: scroll.contentY
                theme: Theme
                model: root.controller?.flatModel
                selected: root.selected
                lifted: root.lifted
                targetIndex: root.targetIndex
                keyboard: root.controller?.keyboardNavigationActive ?? false
                canDrag: !root.controller?.searchQuery
                dragOpacity: LauncherMetrics.dragSourceOpacity
                sections: root.groups
                padding: LauncherMetrics.rowPadding
                gap: LauncherMetrics.rowGap
                tileGap: LauncherMetrics.tileGap
                labelBaseline: LauncherMetrics.tileLabelBaseline
                surface: Theme.foregroundColor(Theme.cardSurface, Theme.isFloatingWindow(root))
                decorate: {
                    const model = root.controller?.flatModel;
                    const icons = SettingsData.dankLauncherV2ShowAppIcons;
                    const badges = SettingsData.dankLauncherV2ShowSourceBadges;
                    const descriptions = SettingsData.dankLauncherV2ShowAppDescriptions;
                    const showPlugin = !root.controller?.activePluginName;
                    const dense = Theme.densityLevel <= -2;
                    const scale = Theme.fontSizeXLarge / Theme.iconSizeLarge;
                    void Shared.Paths.iconThemeRevision;
                    return index => {
                        const item = model?.[index]?.item;
                        if (!item)
                            return {};
                        const app = item.type === "app";
                        const icon = item.icon || "";
                        const symbol = ["material", "nerd"].includes(item.iconType) ? icon || "apps" : icon.startsWith("material:") ? icon.slice(9) : "";
                        const unicode = item.iconType === "unicode" ? icon : icon.startsWith("unicode:") ? icon.slice(8) : "";
                        const source = symbol || unicode ? "" : icon.startsWith("image:") && !icon.startsWith("image://") ? icon.slice(6) : icon.startsWith("svg:") ? icon.slice(4) : Shared.Paths.resolveIconPath(icon);
                        const picture = source.startsWith("/") ? "file://" + source : source;
                        let badge = item.badgeLabel || "";
                        if (!badge && showPlugin && item.type === "plugin")
                            badge = I18n.tr("Plugin");
                        if (!badge && showPlugin && item.type === "setting")
                            badge = I18n.tr("Setting");
                        const origin = badges && app ? item.source : "";
                        let sourceBadge = "";
                        if (["flatpak", "snap", "appimage", "nix"].includes(origin))
                            sourceBadge = "file://" + Quickshell.shellDir + "/assets/package-sources/" + origin + ".svg";
                        if (origin === "steam" || origin === "waydroid")
                            sourceBadge = Quickshell.iconPath(origin, true);
                        return { picture, symbol, unicode, scale, badge, sourceBadge, showIcon: !app || icons,
                            description: item.type === "setting" || (!dense && (!app || descriptions)) };
                    };
                }
                onActivated: index => {
                    const entry = root.controller.flatModel[index];
                    if (entry?.item && !root.suppressClick && root.lifted < 0)
                        root.controller.executeItem(entry.item);
                }
                onContextRequested: (index, x, y) => {
                    const point = rows.mapToItem(null, x, y);
                    root.itemRightClicked(index, root.controller.flatModel[index]?.item, point.x, point.y);
                }
                onPointerMoved: root.controller.keyboardNavigationActive = false
                onGrabbed: (index, x, y) => {
                    const cell = root.cell(index);
                    root.held = index;
                    root.pointer = Qt.point(x, y);
                    root.grab = Qt.point(x - cell.x - tileGap / 2, y + scroll.contentY - cell.y - tileGap / 2);
                    lift.restart();
                }
                onDragging: (x, y) => {
                    if (root.held < 0)
                        return;
                    root.lifted = root.held;
                    root.pointer = Qt.point(x, y);
                    root.updateTarget();
                }
                onReleased: cancelled => root.drop(cancelled)
                Component.onCompleted: scrollWith(scroll)
            }

            Repeater {
                model: root.groups.length
                Heading {
                    required property int index
                    group: root.groups[index]
                    y: (group?.start ?? 0) - root.band
                    visible: (group?.lead ?? 0) > 0
                }
            }
        }
    }

    DEdgeFade {
        target: scroll
        width: parent.width
        height: clipper.anchors.topMargin
    }

    Heading {
        id: sticky
        visible: !!group
        group: {
            if (root.leadingSectionHeaderAtBottom || scroll.contentY <= 0)
                return null;
            let active = null;
            for (const g of root.groups) {
                if (g.start - root.band > scroll.contentY)
                    break;
                active = g;
            }
            return active;
        }
    }

    Heading {
        anchors.bottom: parent.bottom
        popupAbove: true
        group: root.leadingSectionHeaderAtBottom ? root.groups[0] : null
        visible: !!group
    }

    function updateTarget() {
        targetIndex = -1;
        const x = pointer.x;
        const y = pointer.y + scroll.contentY;
        const g = groups.find(group => group.grid && y >= group.start && y < group.end);
        if (!g || x < 0 || x >= g.cellWidth * g.columns || pointer.y < clipper.y || pointer.y >= scroll.height)
            return;
        const at = g.first + Math.floor((y - g.start) / g.pitch) * g.columns + Math.floor(x / g.cellWidth);
        if (at < g.first + g.count && at !== lifted && controller.flatModel[at]?.item?.type === "app")
            targetIndex = at;
    }

    Timer {
        id: lift
        interval: Timing.longPress
        onTriggered: root.lifted = root.held
    }

    Shortcut {
        sequence: "Escape"
        enabled: root.lifted >= 0
        onActivated: root.drop(true)
    }

    function drop(cancelled) {
        lift.stop();
        held = -1;
        if (lifted < 0)
            return;
        suppressClick = true;
        Qt.callLater(() => suppressClick = false);
        const source = controller.flatModel[lifted]?.item;
        const target = controller.flatModel[targetIndex]?.item;
        lifted = -1;
        targetIndex = -1;
        if (!cancelled && source && target && source.id !== target.id)
            Qt.callLater(() => controller.createFolderWith([target.id, source.id]));
    }

    Timer {
        interval: LauncherMetrics.dragScrollInterval
        repeat: true
        running: root.lifted >= 0
        onTriggered: {
            const y = root.pointer.y;
            const direction = y < clipper.y + Theme.spacingXL ? -1 : y > scroll.height - Theme.spacingXL ? 1 : 0;
            if (!direction)
                return;
            scroll.contentY = Math.max(0, Math.min(scroll.contentHeight - scroll.height, scroll.contentY + direction * Theme.spacingL));
            root.updateTarget();
        }
    }

    Loader {
        active: root.lifted >= 0
        x: root.pointer.x - root.grab.x
        y: root.pointer.y - root.grab.y
        sourceComponent: LauncherTile {
            width: (root.cell(root.lifted)?.width ?? 0) - LauncherMetrics.tileGap
            height: (root.cell(root.lifted)?.height ?? 0) - LauncherMetrics.tileGap
            item: root.controller.flatModel[root.lifted]?.item ?? null
            enabled: false
            color: Theme.foregroundColor(Theme.chipSurface, Theme.isFloatingWindow(root))
            scale: LauncherMetrics.dragLiftScale
        }
    }
}
