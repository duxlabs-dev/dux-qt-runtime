import QtQuick

Window {
    id: win
    width: 400; height: 300; visible: true
    ListView {
        id: view; width: 100; height: 50
        model: ListModel {
            ListElement { label: "aa" }
            ListElement { label: "ab" }
            ListElement { label: "ba" }
            ListElement { label: "ba" }
        }
        section.property: "label"
        section.labelPositioning: ViewSection.CurrentLabelAtStart | ViewSection.NextLabelAtEnd
        section.delegate: Item { width: 100; height: 10 }
        delegate: Item { width: 100; height: 20 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(view.currentSection, view.contentHeight, view.contentY)
            view.positionViewAtIndex(2, ListView.Beginning)
            view.forceLayout()
            console.log(view.currentSection, view.contentHeight, view.contentY, view.indexAt(1, view.contentY + 11))
            Qt.quit()
        }
    }
}
