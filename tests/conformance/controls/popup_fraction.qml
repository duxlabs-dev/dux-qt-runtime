import QtQuick
import QtQuick.Controls

// A popup at a fraction of a pixel keeps the width its text needs.
Window {
    width: 400; height: 200; visible: true
    ToolTip {
        id: tip
        margins: 4
        padding: 12
        implicitWidth: words.implicitWidth + 24
        contentItem: Text { id: words; text: tip.text; elide: Text.ElideRight }
    }
    Timer {
        interval: 50; running: true
        onTriggered: {
            let cut = 0, wide = 0
            tip.open()
            for (const text of ["Late film", "Standup", "A longer line of text", "Yoga"])
                for (let i = 0; i < 50; i++) {
                    tip.text = text
                    tip.x = 20 + 100 * i / 7
                    if (tip.x + tip.width > 390) break
                    if (words.truncated) cut++
                    if (tip.width !== tip.implicitWidth) wide++
                }
            console.log("cut", cut, "another width", wide)
            Qt.quit()
        }
    }
}
