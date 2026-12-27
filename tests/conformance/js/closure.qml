import QtQuick

Item {
    function counter(start) { return () => ++start }

    Component.onCompleted: {
        let a = counter(1), b = counter(8)
        console.log(a(), b(), a())
        Qt.quit()
    }
}
