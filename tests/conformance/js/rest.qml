import QtQuick

Item {
    function collect(a, ...others) { console.log(a, others, arguments.length) }

    Component.onCompleted: {
        collect(1, 2, 3)
        collect(...[4, 5])
        Qt.quit()
    }
}
