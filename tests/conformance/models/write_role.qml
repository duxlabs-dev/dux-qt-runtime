import QtQuick

Item {
    ListModel { id: rows; ListElement { amount: 2 } }
    Repeater {
        id: rep
        model: rows
        delegate: Item {
            function edit() { model.amount = 8 }
            property int result: amount
        }
    }

    Component.onCompleted: {
        console.log(rep.itemAt(0).result)
        rep.itemAt(0).edit()
        console.log(rows.get(0).amount, rep.itemAt(0).result)
        Qt.quit()
    }
}
