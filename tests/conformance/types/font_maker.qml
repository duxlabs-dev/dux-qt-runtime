import QtQuick
import QtQuick.Controls.Basic
Item {
    property font f
    Text { id: t }
    Label { id: l }
    TextInput { id: ti }
    Component.onCompleted: {
        const s = (n, f) => { try { console.log(n, f()) } catch (e) { console.log(n, "threw", e) } }
        for (const o of [{ features: { liga: 0, kern: 1 } }, { variableAxes: { wght: 3, wdth: 2.5 } }, { kerning: false }, { preferShaping: false }, { overline: true }, { stretch: 50 }, { letterSpacing: 2.5 }, { styleName: "x", features: { a: 1 } }, { hintingPreference: 2 }, { features: { toolong: 1 } }, { family: "" }, { pointSize: 9.7 }, { capitalization: 3, italic: true }, { variableAxes: { wghtx: 3 } }, { features: 3 }, { stretch: 5000 }, { stretch: -4 }, { weight: 0 }, { pixelSize: NaN }, { letterSpacing: NaN }, { bold: true, weight: 300 }, { wordSpacing: 3 }])
            s(JSON.stringify(o), () => Qt.font(o))
        for (const o of [{}, { family: "a" }, { family: 3 }, { family: null }, { pixelSize: "12" }, { pixelSize: "a" }, { pixelSize: 0 }, { pixelSize: 3.7 }, { pointSize: "a" }, { pointSize: 0 }, { pointSize: -1, bold: true }, { bold: 1 }, { bold: "yes" }, { weight: "Bold" }, { weight: Font.Bold }, { weight: 2000 }, { italic: undefined }, { foo: 1 }, { pixelSize: 5, pointSize: 9 }, { letterSpacing: "2" }, { hintingPreference: 9 }, [1], "Arial,12", null, 5, { family: "a", foo: 2 }, { underline: true, strikeout: true, wordSpacing: 2, kerning: false, preferShaping: false, overline: true }, { families: ["a"] }, { styleName: "Bold" }, { variableAxes: { wght: 3 } }])
            s(JSON.stringify(o), () => Qt.font(o))
        s("text", () => t.font); s("label", () => l.font.family); s("ti", () => ti.font.family)
        s("app", () => Application.font); s("eq", () => f == t.font)
        s("set", () => { f.pixelSize = -2; return f }); s("set", () => { f.pointSize = -2; return f }); s("set", () => { f.weight = 3000; return f }); s("set", () => { f.stretch = -3; return f })
        s("set", () => { f.pixelSize = 7; return f }); s("set", () => { f.pointSize = 8.5; return f }); s("set", () => { f.family = ""; return f }); s("set", () => { f.pixelSize = "a"; return f }); s("set", () => { f.bold = "a"; return f }); s("set", () => { f.family = 3; return f })
        s("set", () => { t.font.pixelSize = 0; return t.font }); s("set", () => { t.font.pointSize = 0; return t.font })
        s("set", () => { t.font.pixelSize = 0.4; return t.font })
        Qt.quit()
    }
}
