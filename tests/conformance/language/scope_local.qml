import QtQuick

Item {
    property int a: 5
    function example(a) {
        let b = a
        { let a = b + 1; console.log(a) }
        console.log(a, this.a)
    }

    Component.onCompleted: {
        example(9)
        Qt.quit()
    }
}
