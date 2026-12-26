import QtQuick

Item {
    property int amount: 1
    Item {
        property int amount: 2
        Component.onCompleted: {
            console.log(amount, parent.amount)
            Qt.quit()
        }
    }
}
