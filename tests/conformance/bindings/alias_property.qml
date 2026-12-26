import QtQuick

Item {
    property int n: 2
    property alias amount: child.width
    Item { id: child; width: n * 2; onWidthChanged: console.log("child", width) }
    onAmountChanged: console.log("alias", amount)

    Component.onCompleted: {
        n++
        amount = 9
        n++
        console.log(amount, child.width)
        Qt.quit()
    }
}
