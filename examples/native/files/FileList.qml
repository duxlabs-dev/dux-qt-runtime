pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import qs.DCommon.Common
import qs.DCommon.FileBrowser
import qs.DCommon.Widgets
import Companion

DFlickable {
    id: list

    property SelectionModel selection: null
    property real iconSize: Style.iconSize
    property int zoom: FileBrowserMetrics.defaultListZoom
    property string renamingPath: ""
    property var cutSet: ({})
    property var childCounts: ({})
    property var columnIds: []
    property var storedWidths: ({})
    property real rowWidth: width
    property bool dragEnabled: true
    property bool dropEnabled: true
    property bool multiSelect: true
    property bool singleClickActivates: false
    property bool chevrons: false
    property string nameHighlight: ""
    property Flickable sidewaysTarget: list
    property var model: null
    property Component header: null
    property real spacing: Style.groupedListGap

    readonly property Item headerItem: headerLoader.item
    readonly property int count: model?.count ?? 0
    readonly property int columnsPerRow: 1
    readonly property bool compact: zoom <= 0
    readonly property real rowHeight: FileBrowserMetrics.listRowHeightFor(iconSize, compact)
    readonly property real rowPitch: rowHeight + spacing
    readonly property real contentOrigin: headerItem?.height ?? 0
    readonly property real leadingX: I18n.isRtl ? Math.max(0, contentWidth - width) : 0
    readonly property int renamedRow: renamingPath === "" ? -1 : rowOf(renamingPath)
    property bool atLeading: true
    property bool hasSeenDrag: false
    property var dropRow: null

    signal itemClicked(int index, int modifiers)
    signal itemActivated(int index)
    signal itemMiddleClicked(int index)
    signal itemContextMenu(int index, real pointX, real pointY, int modifiers)
    signal itemDragStarted(int index)
    signal itemDropped(int index, var drop)
    signal itemSpringLoaded(int index)
    signal renameSubmitted(string path, string name)
    signal renameCancelled
    signal renameDismissed

    function columnWidth(id) {
        return FileColumns.widthFor(id, storedWidths);
    }

    function rowAt(contentY) {
        return Math.floor((contentY - contentOrigin) / rowPitch);
    }

    function topOf(index) {
        return contentOrigin + index * rowPitch;
    }

    function rowOf(path) {
        for (let i = 0; i < count; i++) {
            if (model.get(i).path === path)
                return i;
        }
        return -1;
    }

    function visibleRange() {
        return [Math.max(0, rowAt(contentY)), Math.min(count - 1, rowAt(contentY + height))];
    }

    function indicesIn(rect) {
        const first = Math.max(0, rowAt(rect.y));
        const last = Math.min(count - 1, rowAt(rect.y + rect.height));
        return Array.from({
            "length": Math.max(0, last - first + 1)
        }, (_, i) => first + i);
    }

    function indexAt(x, y) {
        const index = rowAt(y);
        const isOnRow = x >= 0 && x < rowWidth && index >= 0 && index < count && y < topOf(index) + rowHeight;
        return isOnRow ? index : -1;
    }

    function itemAtIndex(index) {
        if (index < 0 || index >= count)
            return null;
        stand.index = index;
        return stand;
    }

    function positionViewAtIndex(index, mode) {
        if (index < 0 || index >= count)
            return;
        const top = topOf(index);
        const end = top + rowHeight - height;
        const isAbove = top < contentY;
        const isBelow = end > contentY;
        let y = contentY;
        switch (mode) {
        case ListView.Beginning:
            y = top;
            break;
        case ListView.Center:
            y = (top + end) / 2;
            break;
        case ListView.End:
            y = end;
            break;
        case ListView.Visible:
            if (top >= contentY + height || top + rowHeight <= contentY)
                y = isAbove ? top : end;
            break;
        default:
            if (isAbove || isBelow)
                y = isAbove ? top : end;
        }
        contentY = Math.max(0, Math.min(contentHeight - height, y));
    }

    function positionViewAtBeginning() {
        contentY = 0;
    }

    function resetScroll() {
        contentY = 0;
    }

    function revealIndex(index) {
        if (index >= 0 && index < count)
            revealRange(topOf(index), topOf(index) + rowHeight);
    }

    function forceLayout() {}

    function scrollSideways(event) {
        const target = sidewaysTarget;
        const room = target ? target.contentWidth - target.width : 0;
        if (room <= 0)
            return false;
        const isTouchpad = event.phase !== Qt.NoScrollPhase && (event.pixelDelta.x !== 0 || event.pixelDelta.y !== 0);
        const delta = isTouchpad ? event.pixelDelta : event.angleDelta;
        const along = Math.abs(delta.x) > Math.abs(delta.y) ? delta.x : delta.y;
        target.contentX = Math.max(0, Math.min(room, target.contentX - (isTouchpad ? along : along / 120 * mouseWheelSpeed)));
        return true;
    }

    onLeadingXChanged: {
        if (atLeading)
            contentX = leadingX;
        atLeading = Math.abs(contentX - leadingX) < 1;
    }
    onContentXChanged: atLeading = Math.abs(contentX - leadingX) < 1

    clip: true
    contentWidth: rowWidth
    contentHeight: contentOrigin + Math.max(0, count * rowPitch - spacing)
    flickableDirection: rowWidth > width ? Flickable.HorizontalAndVerticalFlick : Flickable.VerticalFlick

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        orientation: Qt.Horizontal
        onWheel: event => event.accepted = Math.abs(event.angleDelta.x) > Math.abs(event.angleDelta.y) && list.scrollSideways(event)
    }

    FileIcon {
        id: icons

        visible: false
    }

    FileRows {
        id: rows

        y: list.contentY
        width: list.rowWidth
        height: list.height
        theme: Style
        model: list.model
        describe: {
            const counts = list.childCounts;
            const ids = list.columnIds;
            const looks = Host.appearance;
            looks?.lookup("/");
            const extensions = FileBrowserSettings.showExtensions;
            return index => {
                const entry = list.model.get(index);
                const look = entry.isDir ? looks?.lookup(entry.path) : null;
                const thumbnail = entry.thumbnail || (entry.mime === "image/svg+xml" ? entry.path : "");
                const themed = thumbnail === "" ? Paths.resolveIconPath(look?.icon) || Paths.resolveIconPath(entry.iconName) : "";
                const picture = thumbnail !== "" || themed.startsWith("/") ? FilePaths.toFileUrl(thumbnail || themed) : themed;
                return {
                    "name": FileFormat.shownName(entry.displayName, entry.name, entry.isDir),
                    "cells": ids.map(id => FileColumns.value(id, entry, counts[entry.path] ?? -1)),
                    "picture": picture,
                    "glyph": picture === "" ? (typeof FileFormat.glyphFor === "function" ? FileFormat : icons).glyphFor(entry.iconName) : ""
                };
            };
        }
        columns: list.columnIds.map(id => ({
                    "width": list.columnWidth(id),
                    "isAtEnd": FileColumns.specFor(id)?.align === Text.AlignRight
                }))
        selected: list.selection?.paths ?? []
        cut: Object.keys(list.cutSet).filter(path => list.cutSet[path] === true)
        cursorPath: {
            const cursor = list.selection?.cursorPath ?? "";
            return list.selection?.showsCursor(cursor) ? cursor : "";
        }
        renamingPath: list.renamingPath
        target: list.dropRow?.row ?? -1
        highlight: list.nameHighlight
        rowHeight: list.rowHeight
        spacing: list.spacing
        lead: list.contentOrigin
        padding: FileBrowserMetrics.listRowPadding
        gap: FileBrowserMetrics.listRowGap
        columnGap: FileBrowserMetrics.columnGap
        iconSize: list.iconSize
        nameSize: FileBrowserSettings.fileNamePixelSize
        emblemSize: Math.round(Math.min(list.iconSize * FileBrowserMetrics.emblemMaxRatio, Math.max(FileBrowserMetrics.emblemMinSize, list.iconSize * FileBrowserMetrics.emblemRatio)))
        emblemInset: Math.round(list.iconSize * FileBrowserMetrics.emblemInsetRatio)
        hasChevrons: list.chevrons
        canDrag: list.dragEnabled
        opensAtOnce: list.singleClickActivates

        onRowPressed: (index, modifiers) => list.itemClicked(index, modifiers)
        onRowOpened: index => list.itemActivated(index)
        onRowMiddlePressed: index => list.itemMiddleClicked(index)
        onRowDragged: index => list.itemDragStarted(index)
        onRowAsked: (index, x, y, modifiers) => {
            const point = mapToItem(list, x, y);
            list.itemContextMenu(index, point.x, point.y, modifiers);
        }

        Component.onCompleted: scrollWith(list)
    }

    Item {
        id: stand

        property int index: -1

        function containsContent(x, y) {
            return index === list.renamedRow || rows.hasContent(index, x, y);
        }

        y: list.topOf(index)
        width: list.rowWidth
        height: list.rowHeight
    }

    Loader {
        id: headerLoader

        sourceComponent: list.header
    }

    Loader {
        readonly property real before: FileBrowserMetrics.listRowPadding + list.iconSize + FileBrowserMetrics.listRowGap
        readonly property real after: list.columnIds.reduce((sum, id) => sum + list.columnWidth(id) + FileBrowserMetrics.columnGap, FileBrowserMetrics.listRowPadding)

        z: 1
        x: I18n.isRtl ? after : before
        y: list.topOf(list.renamedRow) + (list.rowHeight - height) / 2
        width: list.rowWidth - before - after
        active: list.renamedRow >= 0
        sourceComponent: InlineRename {
            name: list.model.get(list.renamedRow)?.name ?? ""
            isDir: list.model.get(list.renamedRow)?.isDir ?? false
            onCommitted: name => list.renameSubmitted(list.renamingPath, name)
            onCancelled: list.renameCancelled()
            onDismissed: list.renameDismissed()
            Component.onCompleted: begin()
        }
    }

    Connections {
        target: FileDragHover

        function onAreaChanged() {
            list.hasSeenDrag = true;
        }
    }

    Repeater {
        id: folders

        readonly property int first: Math.max(0, list.rowAt(list.contentY))

        model: list.hasSeenDrag ? Math.ceil(list.height / list.rowPitch) + 1 : 0

        FileDropArea {
            id: folder

            required property int index

            readonly property int row: folders.first + (index - folders.first % folders.count + folders.count) % folders.count
            readonly property var entry: row < list.count ? list.model.get(row) : null

            y: list.topOf(row)
            width: list.rowWidth
            height: list.rowHeight
            dropPath: entry?.path ?? ""
            enabled: list.dropEnabled && (entry?.isDir ?? false) && row !== list.renamedRow
            springLoad: !(list.selection?.contains(dropPath) ?? false)
            onDropped: drop => list.itemDropped(row, drop)
            onSpringLoaded: list.itemSpringLoaded(row)
            onContainsDragChanged: {
                if (containsDrag)
                    list.dropRow = folder;
                else if (list.dropRow === folder)
                    list.dropRow = null;
            }
        }
    }

    ScrollBar.horizontal: DHorizontalScrollbar {
        targetFlickable: list
    }
}
