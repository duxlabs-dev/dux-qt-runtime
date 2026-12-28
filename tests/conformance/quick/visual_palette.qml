import QtQuick
Item {
    SystemPalette { id: s }
    Palette { id: p }
    Component.onCompleted: {
        console.log(s.colorGroup, s.window, s.text, s.base, s.accent)
        s.colorGroup = SystemPalette.Disabled
        console.log(s.colorGroup, s.window, s.text, s.base, s.accent)
        console.log(p.text,p.active.text,p.disabled.text,p.inactive.text)
        p.text = "blue"
        console.log(p.text,p.active.text,p.disabled.text,p.inactive.text)
        p.active.text = "red"
        console.log(p.text,p.active.text,p.disabled.text,p.inactive.text)
        Qt.quit()
    }
}
