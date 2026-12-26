import QtQuick

// Of two mistakes the first object's is told, also when that one's last property is fine.
Item {
    Component.onCompleted: {
        const c = Qt.createComponent("first_of_two_mistakes/MistakenTwice.qml");
        console.log(c.status, c.errorString());
        Qt.quit();
    }
}
