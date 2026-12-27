import QtQuick
Item {
    id: root
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    component Caption: Text {
        width: 132
        text: "Aster"
        horizontalAlignment: Text.AlignLeft
    }
    Repeater {
        id: items
        model: 0
        delegate: Row { Column { Caption {} } }
    }
    Component.onCompleted: {
        items.model = 1
        const text = items.itemAt(0).children[0].children[0]
        console.log(text.horizontalAlignment, text.effectiveHorizontalAlignment)
        LayoutMirroring.enabled = false
        console.log(text.effectiveHorizontalAlignment)
        Qt.quit()
    }
}
