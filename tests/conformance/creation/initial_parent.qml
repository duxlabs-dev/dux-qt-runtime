import QtQuick

Item {
    property int n: { console.log("root"); return 4 }
    Item {
        property int twice: { console.log("child"); return n * 2 }
        onTwiceChanged: console.log("child changed", twice)
        Component.onCompleted: console.log("child done", twice)
    }

    Component.onCompleted: {
        console.log("root done", n)
        Qt.quit()
    }
}
