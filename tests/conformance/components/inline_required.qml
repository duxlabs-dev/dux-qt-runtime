import QtQuick

Item {
    component Cell: Item {
        required property int n
        property int area: n * n
    }
    Cell { id: a; n: 4 }
    Cell { id: b; n: a.area }

    Component.onCompleted: {
        console.log(a.area, b.area)
        a.n = 3
        console.log(b.n, b.area)
        Qt.quit()
    }
}
