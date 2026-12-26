import QtQuick
Window {
    id: w; visible: true; width: 100; height: 100
    palette { active.text: "#aa0000"; inactive.text: "#00aa00"; disabled.text: "#0000aa" }
    Item {
        id: i
        onPaletteChanged: console.log("i changed", palette.text)
        Item { id: off; enabled: false; Item { id: under } }
    }
    Item { id: decl; palette: Palette { text: "#123123"; disabled.text: "#321321" } }
    Item { id: bound; palette: decl.palette }
    function all(s) { console.log(s, w.active, w.palette.text, i.palette.text, off.palette.text, under.palette.text, decl.palette.text, bound.palette.text) }
    Component.onCompleted: all("start")
    Timer {
        interval: 100; running: true
        onTriggered: {
            all("shown")
            decl.palette.text = "#999999"
            all("set")
            console.log(bound.palette.disabled.text, bound.palette === decl.palette)
            Qt.quit()
        }
    }
}
