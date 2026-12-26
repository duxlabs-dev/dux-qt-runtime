import QtQuick
Item {
    id: root
    property color c: "red"
    function t(n, f) { try { root.c = "#80ff0000"; f(); console.log(n, root.c, root.c.a, root.c.r) } catch (e) { console.log(n, "threw", e) } }
    Component.onCompleted: {
        for (const m of ["a", "hsvHue", "hsvSaturation", "hsvValue", "hslHue", "hslSaturation", "hslLightness"])
            for (const v of [-1, -0.001, 1.001, 2, NaN, 1.0000001, undefined, "x", {}])
                t(m + " " + v, () => root.c[m] = v)
        const s = (n, f) => { try { console.log(n, f()) } catch (e) { console.log(n, "threw", e) } }
        for (const v of [-1, 2, NaN, Infinity]) {
            s("rgba", () => Qt.rgba(v, 0, 0, 1))
            s("rgba", () => Qt.rgba(1, 0, 0, v))
            s("hsla", () => Qt.hsla(v, 1, 0.5, 1))
            s("hsla", () => Qt.hsla(0.5, v, 0.5, 1))
            s("hsla", () => Qt.hsla(0.5, 1, 0.5, v))
            s("hsva", () => Qt.hsva(v, 1, 0.5, 1))
            s("hsva", () => Qt.hsva(0.5, 1, v, 1))
            s("hsva", () => Qt.hsva(0.5, 1, 1, v))
            s("alpha", () => Qt.alpha("red", v))
            s("lighter", () => Qt.lighter("red", v))
            s("darker", () => Qt.darker("red", v))
            s("Color", () => Color.rgba(v, 0, 0, 1))
            s("Color", () => Color.hsla(v, 0, 0, 1))
            s("Color", () => Color.transparent("red", v))
            s("Color", () => Color.lighter("red", v))
            s("Color", () => Color.darker("red", v))
            s("Color", () => Color.blend("red", "blue", v))
            s("m", () => c.alpha(v))
            s("m", () => c.lighter(v))
            s("m", () => c.darker(v))
        }
        s("escape", () => Qt.escapeHtml("a<b>&\"'"))
        Qt.quit()
    }
}
