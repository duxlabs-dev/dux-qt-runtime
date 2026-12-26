import QtQuick
import Quickshell

// Expected lines are dux-qt-runtime's for this file.
Item {
    id: root
    property var lines: []
    property string told
    // The launcher's own steps: Controller._applyHighlights, Scorer.flattenSections and ResultsList._rebuild.
    property var kept: ["Files", "Firefox", "Fish"].map(n => ({ id: n, name: n, _hName: "", _hRich: false }))
    property var sections: []
    property var rows: []
    property bool grid: false
    property var cache: null

    function apply(items, query) {
        for (const item of items) {
            if (!query) { item._hName = item.name; item._hRich = false; continue }
            const at = item.name.toLowerCase().indexOf(query);
            item._hName = at < 0 ? item.name : item.name.substring(0, at) + "<b>" + item.name.substring(at, at + query.length) + "</b>" + item.name.substring(at + query.length);
            item._hRich = true;
        }
    }
    // The items stay the objects they were. Without a query so do the sections and their array.
    function search(query) {
        const made = [{ id: "apps", items: kept.filter(i => i.name.toLowerCase().includes(query)) }];
        if (!query && !cache)
            cache = made;
        const next = query ? made : cache;
        apply(next[0].items, query);
        sections = next;
    }
    onSectionsChanged: if (sections.length) rebuild()
    function rebuild() {
        const rows = [], items = sections[0].items;
        if (grid)
            rows.push({ _rowId: "gr_apps_0", type: "grid_row", items: items.map((item, i) => ({ item: item, flatIndex: i })) });
        else
            items.forEach((item, i) => rows.push({ _rowId: item.id, type: "list_item", item: item, flatIndex: i }));
        root.rows = rows;
    }
    component Shown: Item {
        id: shown
        property var item: null
        property int told: 0
        onItemChanged: told++
        property alias text: name.text
        property bool rich: name.textFormat === Text.StyledText
        Text { id: name; text: shown.item?._hName ?? shown.item?.name ?? ""; textFormat: !shown.item?._hRich ? Text.PlainText : Text.StyledText }
    }
    width: 300
    height: 300
    ListView {
        id: list
        anchors.fill: parent
        model: ScriptModel { values: root.rows; objectProp: "_rowId" }
        delegate: Item {
            id: row
            required property var modelData
            required property int index
            readonly property var rowData: modelData
            property alias cells: cells
            property alias one: one
            width: 300; height: 30
            Shown { id: one; item: row.rowData?.item ?? null }
            Row { Repeater { id: cells; model: row.rowData?.items ?? []
                Item { id: cell; required property var modelData; required property int index; property alias shown: s
                    Shown { id: s; item: cell.modelData?.item ?? null } } } }
        }
    }
    function show(what) {
        list.forceLayout();
        const out = [];
        for (let i = 0; i < list.count; i++) {
            const row = list.itemAtIndex(i);
            if (!grid) { out.push(row.one.text + " " + row.one.rich + " " + row.one.told); continue }
            for (let k = 0; k < row.cells.count; k++) { const s = row.cells.itemAt(k).shown; out.push(s.text + " " + s.rich + " " + s.told) }
        }
        lines.push((grid ? "grid" : "list") + " " + what + ": " + out.join(", "));
    }
    Component.onCompleted: {
        for (const g of [false, true]) {
            grid = g;
            for (const q of ["f", "fi", "fi", "", "", "fir", "f", "", "f"]) {
                search(q);
                show(q);
            }
            // In place, then the same array again.
            apply(sections[0].items, "is");
            show("not set");
            sections = sections;
            show("set again");
            rows = [];
        }
        told = lines.join("\n");
    }
}
