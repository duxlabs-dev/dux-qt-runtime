import QtQuick

// A turn of the wheel right before every frame still moves the list.
Window {
    visible: true
    width: 200
    height: 200
    property var input: ["move 100 100","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8","wheel 100 100 0 -120","wait 8", "call far"]
    function far() { console.log(list.contentY > 100) }
    ListView {
        id: list
        anchors.fill: parent
        model: 1000
        delegate: Item { width: 200; height: 40 }
    }
}
