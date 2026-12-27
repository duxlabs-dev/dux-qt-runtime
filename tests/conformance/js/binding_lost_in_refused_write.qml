import QtQuick

// A write to a field that is refused still ends the binding of the property. A refused write to all of it does not.
Item {
    property int k: 1
    property var u: Qt.url("file:///a")
    property point p: Qt.point(k, 0)
    property point q: Qt.point(k, 0)
    property color c: Qt.rgba(k, 0, 0, 1)
    property int n: k
    property rect r: Qt.rect(k, 0, 0, 0)
    function t(n, f) { try { f(); console.log(n) } catch (e) { console.log(n, e) } }
    Component.onCompleted: {
        t("p", () => { p.x = u })
        t("q", () => { q = "zz" })
        t("c", () => { c.r = u })
        t("n", () => { n = "zz" })
        t("r", () => { r.x = "zz" })
        k = 2
        console.log(p, q, c, n, r)
        Qt.quit()
    }
}
