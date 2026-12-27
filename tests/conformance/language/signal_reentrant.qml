import QtQuick

Item {
    signal ping(int n)
    onPing: function(n) {
        console.log("enter", n)
        if (n < 2) ping(n + 1)
        console.log("exit", n)
    }

    Component.onCompleted: {
        ping(0)
        Qt.quit()
    }
}
