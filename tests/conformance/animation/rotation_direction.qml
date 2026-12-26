import QtQuick

Item {
    id: box; rotation: 350
    RotationAnimation {
        id: spin; target: box; property: "rotation"
        direction: RotationAnimation.Shortest
        to: 10; duration: 32
        onFinished: { console.log("end", box.rotation); Qt.quit() }
    }

    Component.onCompleted: {
        spin.start()
        console.log("start", rotation)
    }
}
