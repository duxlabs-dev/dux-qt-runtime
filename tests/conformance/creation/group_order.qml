import QtQuick
Item {
    id: root
    component P: Item {
        property alias pa: a
        property alias pb: b
        Palette { id: a; onChanged: console.log("a", a.active.text, a.active.button, a.inactive.text) }
        Palette { id: b; onChanged: console.log("b", b.text, b.button) }
    }
    P {
        pa.text: "#111111"
        pb.text: "#222222"
        Component.onCompleted: console.log("first")
    }
    P {
        pb { text: "#111111"; button: "#222222" }
        pa { active.text: "#555555"; button: "#666666"; inactive.text: "#777777"; active.button: "#888888" }
        Component.onCompleted: console.log("second")
    }
    P {
        id: p
        onPaChanged: console.log("never")
        palette.text: "#010101"
        onPaletteChanged: console.log("own", palette.text)
        pa.text: "#111111"
        pb.text: "#222222"
        Component.onCompleted: console.log("third")
    }
    Component.onCompleted: { console.log("done"); Qt.quit() }
}
