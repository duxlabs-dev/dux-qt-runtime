import QtQuick

Item {
    id: root
    property int n: 10
    function read() { return n }
    Item {
        id: child
        property int n: 20
        function both() { return [n, root.read()] }
    }

    Component.onCompleted: {
        console.log(child.both())
        Qt.quit()
    }
}
