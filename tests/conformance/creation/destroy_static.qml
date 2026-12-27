import QtQuick

Item {
    Item { id: fixed }

    Component.onCompleted: {
        try { fixed.destroy() } catch (e) { console.log(String(e)) }
        console.log(children.length)
        Qt.quit()
    }
}
