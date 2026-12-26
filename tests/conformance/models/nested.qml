import QtQuick

Item {
    ListModel {
        id: rows
        ListElement {
            title: "a"
            parts: [ListElement { price: 4 }, ListElement { price: 8 }]
        }
    }

    Component.onCompleted: {
        let inner = rows.get(0).parts
        console.log(inner.count, inner.get(0).price)
        inner.append({price: 9})
        inner.setProperty(1, "price", 3)
        console.log(rows.get(0).parts.count, inner.get(1).price, inner.get(2).price)
        Qt.quit()
    }
}
