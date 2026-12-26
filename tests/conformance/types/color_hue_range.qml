import QtQuick
Item {
    Component.onCompleted: {
        for (const h of [-2, -1, -0.5, -0.0001, 0, 1, 1.5])
            console.log(h, Qt.hsla(h, 1, 0.5, 1), Qt.hsva(h, 1, 0.5, 1), Qt.hsla(0.5, h, 0.5, 1), Qt.hsla(0.5, 1, h, 1),  Qt.hsva(0.5, h, 0.5, 1), Qt.hsva(0.5, 1, h, 1), Color.hsla(h, 1, 0.5, 1), Color.hsva(h, 1, 0.5, 1))
        Qt.quit()
    }
}
