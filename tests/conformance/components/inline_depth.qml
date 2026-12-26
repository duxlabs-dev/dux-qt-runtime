import QtQuick

Item {
    id: root
    property int value: 41
    component Digit: Item {
        property int number: root.value
        property int other: value + 1
    }
    component RowOfDigits: Item {
        property alias child: digit
        Digit { id: digit }
    }
    Digit { id: direct }
    RowOfDigits { id: nested }
    Component.onCompleted: {
        console.log(direct.number, nested.child.number, direct.other, nested.child.other)
        value = 8
        console.log(direct.number, nested.child.number, direct.other, nested.child.other)
        Qt.quit()
    }
}
