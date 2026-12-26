import QtQuick

Item {
    Component.onCompleted: {
        let flags = Qt.AlignRight | Qt.AlignVCenter
        console.log(flags, flags & Qt.AlignHorizontal_Mask, flags & Qt.AlignVertical_Mask)
        Qt.quit()
    }
}
