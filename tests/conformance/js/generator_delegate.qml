import QtQuick

Item {
    Component.onCompleted: {
        function* gen() { yield* [1, 2]; yield 3 }
        console.log(Array.from(gen()))
        Qt.quit()
    }
}
