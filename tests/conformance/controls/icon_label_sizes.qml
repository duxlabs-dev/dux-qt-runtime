import QtQuick
import QtQuick.Controls.impl
Item {
    id: root
    property url wide: "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'><rect width='20' height='10'/></svg>"
    IconLabel { id: plain; icon.source: root.wide }
    IconLabel { id: narrow; icon.source: root.wide; icon.width: 8 }
    IconLabel { id: low; icon.source: root.wide; icon.height: 20 }
    IconLabel { id: square; icon.source: root.wide; icon.width: 40; icon.height: 40 }
    IconLabel { id: padded; icon.source: root.wide; leftPadding: 1; rightPadding: 2; topPadding: 3; bottomPadding: 4 }
    IconLabel { id: textOnly; icon.source: root.wide; display: IconLabel.TextOnly }
    IconLabel { id: unknown; icon.name: "no-theme-has-this"; icon.source: root.wide }
    IconLabel { id: none }
    IconImage { id: image; source: root.wide }
    IconImage { id: fixed; source: root.wide; sourceSize.width: 10 }
    function show(what, label) {
        const image = label.children.find(c => c.source !== undefined && c.visible)
        console.log(what, label.implicitWidth, label.implicitHeight,
            image ? [image.x, image.y, image.width, image.height].join("/") : "no image")
    }
    Timer {
        interval: 100; running: true
        onTriggered: {
            for (const [name, label] of Object.entries({plain, narrow, low, square, padded, textOnly, unknown, none}))
                root.show(name, label)
            console.log(image.width, image.height, fixed.width, fixed.height)
            plain.icon.width = 10
            root.show("width set", plain)
            plain.icon.width = 0
            root.show("width taken back", plain)
            narrow.icon.source = ""
            root.show("source taken back", narrow)
            Qt.quit()
        }
    }
}
