import QtQuick
Item {
    width: 470; height: 528
    ListView {
        id: list
        anchors.fill: parent
        model: 14
        currentIndex: -1
        topMargin: 16
        delegate: Item { width: 470; height: 38 }
    }
    property var scroller: list
    Binding {
        target: scroller
        property: "bottomMargin"
        value: 96
        when: scroller instanceof Flickable
    }
    Timer {
        running: true; interval: 40
        onTriggered: {
            for(const i of [9,12,13,0]){
                list.positionViewAtIndex(i,ListView.Center)
                console.log(list.contentY, list.bottomMargin, list.contentHeight)
            }
            list.positionViewAtBeginning()
            console.log(list.contentY)
            list.positionViewAtEnd()
            console.log(list.contentY)
            Qt.quit()
        }
    }
}
