import QtQuick

Item {
    Repeater {
        id: rep
        model: 1
        delegate: Item { required property string absent }
    }

    Component.onCompleted: {
        console.log(rep.count, rep.itemAt(0))
        Qt.quit()
    }
}
