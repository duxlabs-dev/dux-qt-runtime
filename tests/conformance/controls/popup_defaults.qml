import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T

Item {
    T.Popup { id: t }
    Popup { id: p }
    ToolTip { id: tip; text: "tip" }
    Menu { id: menu }
    Drawer { id: drawer }
    Dialog { id: dialog }
    Component.onCompleted: {
        for (let c of [t, p, tip, menu, drawer, dialog])
            console.log(c.modal, c.dim, c.focus, c.closePolicy, c.margins, c.padding, c.spacing, c.visible, c.opened)
        p.margins = 6
        p.leftMargin = 3
        p.margins = 9
        console.log(p.leftMargin, p.topMargin, p.bottomMargin, p.rightMargin)
        p.leftMargin = undefined
        p.modal = true
        console.log(p.leftMargin, p.dim)
        p.dim = false
        p.dim = undefined
        console.log(p.dim)
        Qt.quit()
    }
}
