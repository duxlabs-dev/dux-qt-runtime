import QtQuick
import QtQuick.Effects
import QtQuick.Layouts

// A row of the list, with what only some of the rows have.
Item {
    id: root
    required property int index
    required property var modelData
    readonly property bool chosen: !!Entries.chosen[modelData.name]
    readonly property bool hovered: hover.hovered
    signal opened(var entry)
    Accessible.role: Accessible.ListItem
    Accessible.name: modelData.name

    width: ListView.view?.width ?? 0
    height: 52
    ListView.onPooled: opacity = 0
    ListView.onReused: opacity = 1

    Rectangle {
        anchors { fill: parent; leftMargin: 6; rightMargin: 6; topMargin: 1; bottomMargin: 1 }
        radius: 12
        color: root.chosen ? Colors.faded(Colors.accent, 0.3) : root.hovered ? Colors.raised : "transparent"
        border { width: root.chosen ? 1 : 0; color: Colors.accent }
        Behavior on color { ColorAnimation { duration: Colors.quick } }
    }
    RowLayout {
        anchors { fill: parent; leftMargin: 16; rightMargin: 16 }
        spacing: 12
        Item {
            implicitWidth: 32
            implicitHeight: 32
            Loader {
                anchors.fill: parent
                active: root.index % 4 === 0
                asynchronous: true
                sourceComponent: Image {
                    source: root.index % 8 ? "drawing.svg" : "../../conformance/quick/visual_image/sample.png"
                    sourceSize { width: 64; height: 64 }
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    cache: true
                }
            }
            Icon { anchors.centerIn: parent; visible: root.index % 4; text: root.modelData.folder ? "folder" : "list"; size: 24; filled: root.modelData.folder }
        }
        Column {
            Layout.fillWidth: true
            spacing: 2
            Text {
                width: parent.width
                text: root.modelData.name
                elide: Text.ElideMiddle
                color: Colors.ink
                font { family: Colors.face; pixelSize: 14; bold: root.chosen }
            }
            Text {
                width: parent.width
                text: root.modelData.time.toLocaleDateString(Qt.locale(), Locale.ShortFormat) + " · " + root.modelData.kind
                elide: Text.ElideRight
                color: Colors.faded(Colors.ink, 0.7)
                font { family: Colors.face; pixelSize: 12 }
            }
        }
        Text { visible: !root.modelData.folder; text: Entries.size(root.modelData.bytes); color: Colors.ink; font { pixelSize: 12; features: ({ tnum: 1 }) } }
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        acceptedModifiers: Qt.NoModifier
        onTapped: Entries.toggle(root.modelData.name)
        onDoubleTapped: root.opened(root.modelData)
    }
    TapHandler { acceptedButtons: Qt.RightButton; onTapped: root.opened(root.modelData) }
    DragHandler { target: null; enabled: root.chosen }
}
