import QtQuick
Window {
    id: w; visible: true
    palette { active.text: "#aa0000"; inactive.text: "#00aa00" }
    Component { id: comp; Item { onPaletteChanged: console.log("changed", palette.text); palette.button: "red"; Component.onCompleted: console.log("made") } }
    Item { id: i; palette.button: "red"; onPaletteChanged: console.log("i changed", palette.text) }
    Component.onCompleted: {
        console.log("completed")
        const o = comp.createObject(null)
        console.log(o.palette.text)
        o.parent = w.contentItem
        console.log(o.palette.text)
        o.parent = null
        console.log(o.palette.text)
        Qt.quit()
    }
}
