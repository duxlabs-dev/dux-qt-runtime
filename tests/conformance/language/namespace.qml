import QtQuick as Q

Q.Item {
    Q.Component.onCompleted: {
        console.log(Q.Item.Center, Q.Text.AlignHCenter, typeof Item)
        Qt.quit()
    }
}
