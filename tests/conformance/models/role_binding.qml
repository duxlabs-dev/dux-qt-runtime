import QtQuick

Item {
    ListModel { id: rows; ListElement { price: 3 } }
    property int price: rows.get(0).price
    onPriceChanged: console.log("price", price)

    Component.onCompleted: {
        rows.setProperty(0, "price", 4)
        rows.get(0).price = 7
        console.log(price)
        Qt.quit()
    }
}
