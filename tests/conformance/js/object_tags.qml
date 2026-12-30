import QtQuick
Item {
    id: root
    property list<int> ints: [3, 1, 2]
    property list<QtObject> objs: [root]
    property color c: "red"
    property point p
    property font fo
    property url u: "file:///a"
    property date d: new Date(0)
    property var o: ({a: 1})
    signal sg
    function fn() {}
    ListModel { id: lm; ListElement { a: 1; b: [ ListElement { x: 1 } ] } }
    Component { id: comp; Item {} }
    function t(n, v) { console.log(n, Object.prototype.toString.call(v), typeof v, v instanceof Object, [0].concat(v).length, 0) }
    Component.onCompleted: {
        t("ints", ints); t("objs", objs); t("color", c); t("point", p); t("font", fo); t("url", u); t("date", d); t("var", o); t("root", root); t("comp", comp)
        t("lm", lm); t("row", lm.get(0)); t("signal", sg); t("fn", fn); t("method", root.forceActiveFocus); t("enum", Text.AlignLeft); t("type", Text)
        t("Math", Math); t("JSON", JSON); t("arrow", () => 1); t("args", (function () { return arguments })(1)); t("sym", Symbol.iterator); t("map", new Map()); t("prom", Promise.resolve())
        t("re", /a/); t("err", new Error("x")); t("ab", new ArrayBuffer(2)); t("u8", new Uint8Array(2)); t("null", null)
        t("console", console)
    }
    Timer { interval: 1; running: true; onTriggered: Qt.quit() }
}
