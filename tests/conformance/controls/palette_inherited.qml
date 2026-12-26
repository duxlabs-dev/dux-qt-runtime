import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow {
    id: w; visible: true; width: 100; height: 100
    palette { window: "red"; active.base: "blue"; inactive.base: "green" }
    Control { id: c }
    Rectangle { id: r; palette.windowText: "gray"; Control { id: d; palette { text: "orange" } Control { id: e } } }
    Component { id: ctl; Control { } }
    Component { id: comp; Item { } }
    Component.onCompleted: {
        console.log(w.palette.base, c.palette.window, c.palette.base, c.palette.active.base, c.palette.inactive.base)
        console.log(d.palette.windowText, d.palette.text, e.palette.windowText, e.palette.text, e.palette.window)
        d.palette.window = "white"
        console.log(e.palette.window, w.palette.window)
        const o = comp.createObject(null), q = ctl.createObject(null)
        q.parent = r
        console.log(q.palette.window, q.palette.windowText)
        o.palette.text = "cyan"
        q.parent = o
        console.log(q.palette.text)
        o.enabled = false
        console.log(o.palette.text, o.palette.windowText, q.palette.text)
    }
    Timer {
        interval: 100; running: true
        onTriggered: {
            console.log(w.active, w.palette.base, c.palette.base)
            w.palette.base = "black"
            console.log(w.palette.base, w.palette.active.base, w.palette.inactive.base, w.palette.disabled.base, c.palette.base)
            Qt.quit()
        }
    }
}
