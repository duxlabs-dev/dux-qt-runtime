import QtQuick

// What the fields of values make of other things.
Item {
    property color c: "red"
    property point pt
    property var u: Qt.url("file:///a")
    property list<int> ints
    property font f: Qt.font({ pixelSize: 5 })
    property color half: Qt.hsla(0.5, 1, 0.25, 1)
    function t(n, f) { try { console.log(n, f()) } catch (e) { console.log(n, "threw", e) } }
    Component.onCompleted: {
        t("alpha", () => { c.a = u; return c })
        t("lightness", () => { c.hslLightness = u; return c })
        t("url", () => { pt.x = u; return pt })
        t("text", () => { pt.x = "3"; return pt })
        t("true", () => { pt.x = true; return pt })
        t("null", () => { pt.x = null; return pt })
        t("nothing", () => { pt.x = []; return pt })
        t("one", () => { pt.x = [7]; return pt })
        t("list", () => Qt.size(1, ints))
        t("one number", () => { ints = [4]; return Qt.size(ints, 1) })
        t("no number", () => { pt.x = "zz"; return pt })
        t("index", () => { pt[0] = 5; return pt })
        t("point size", () => { f.pointSize = 6; return f.pixelSize })
        t("made", () => Qt.font({ pixelSize: 5, pointSize: 6 }).pixelSize)
        t("darker", () => Qt.darker(half, 1.5))
        t("half", () => half.g)
        Qt.quit()
    }
}
