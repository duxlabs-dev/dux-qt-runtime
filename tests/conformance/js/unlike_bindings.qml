import QtQuick
Item {
    id: root; property string at
    QtObject { id: plain }
    Image { id: img }
    Component { id: comp; Item {} }
    QtObject {
        id: t
        property int i: 7
        property real d: 7
        property bool b: false
        property string s: "7"
        property url u: "file:///7"
        property color c: "red"
        property date w: new Date(0)
        property point p: Qt.point(7, 7)
        property size z: Qt.size(7, 7)
        property rect r: Qt.rect(7, 7, 7, 7)
        property font f: Qt.font({ family: "Seven", pixelSize: 7 })
        property vector3d v: Qt.vector3d(7, 7, 7)
        property Item o
        property QtObject q
        property Component k
        property list<Item> l
        property list<int> li: [7]
        property list<string> ls: ["7"]
        property var a: 7
    }
    readonly property var first: ({ i: 7, d: 7, b: false, s: "7", u: "file:///7", c: "red", w: new Date(0), p: Qt.point(7, 7), z: Qt.size(7, 7), r: Qt.rect(7, 7, 7, 7), f: Qt.font({ family: "Seven", pixelSize: 7 }), v: Qt.vector3d(7, 7, 7), o: null, q: null, k: null, l: [], li: [7], ls: ["7"], a: 7 })
    readonly property var known: ["x", "12", "1.5", "blue", "2020-01-02", "3,4", "3", "3x4"]
    readonly property var values: ({
        undef: undefined, null: null, yes: true, int: 3, real: 3.7, big: 1e12, nan: NaN, text: "x", num: "12", numr: "1.5", empty: "", red: "blue",
        obj: { x: 1, y: 2, width: 3, height: 4 }, bare: {}, arr: [1, 2], arrs: ["a"], none: [], date: new Date(5), item: img, qt: plain, comp: comp,
        point: Qt.point(1, 2), size: Qt.size(1, 2), color: Qt.color("blue"), url: Qt.url("file:///a"), regexp: /a/, fn: function () {}, list: root.children, dates: "2020-01-02", pts: "3,4", szs: "3x4"
    })
    function show(v) {
        if (v !== null && typeof v === "object" && v.z !== undefined && v.x !== undefined && v.parent === undefined) return "v" + [v.x, v.y, v.z]
        if (v === null || v === undefined) return String(v)
        if (typeof v === "object" && v.length !== undefined && typeof v !== "string") return "[" + Array.from(v).filter(x => x !== null).map(x => show(x)) + "]"
        // The default font is up to the system.
        if (v.pixelSize !== undefined) return `${v.family === "Seven" || known.includes(v.family) ? v.family : "default"} ${v.family === "Seven" ? v.pixelSize : ""}`
        return String(v).replace(/\(0x\w+\)/, "")
    }
    Component.onCompleted: {
        for (const name in t) {
            if (name === "objectName" || name.endsWith("Changed")) continue
            const was = first[name]
            for (const v in values) {
                if (v === "fn" && name === "a" || v === "item" && name === "r" || v === "empty" && name === "f") continue
                let said = ""
                try { root.at = v; t[name] = Qt.binding(() => root.values[root.at]) } catch (e) { said = " ! " + String(e).replace(/\(0x\w+\)/, "") }
                console.log(name, v, show(t[name]) + said)
                try { t[name] = was } catch (e) { console.log("back", e) }
            }
        }
        Qt.quit()
    }
}
