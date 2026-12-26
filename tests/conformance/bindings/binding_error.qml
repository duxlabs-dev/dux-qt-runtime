import QtQuick

Item {
    property var ref: null
    property int result: ref.amount

    Component.onCompleted: {
        console.log(result)
        ref = {amount: 4}
        console.log(result)
        Qt.quit()
    }
}
