import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// The page shares its current selection, search and theme with every row.
Rectangle {
    id: row
    required property int index
    required property var page
    readonly property var entry: page.options[index]
    readonly property bool selected: page.selection === index
    readonly property bool matches: !page.search || entry.name.toLowerCase().includes(page.search)
    readonly property color ink: selected ? TrainTheme.accent : TrainTheme.ink
    width: parent.width
    height: visible ? 60 : 0
    visible: matches
    color: selected ? "#493461" : index % 2 ? "#372e47" : "#241e30"
    radius: page.rounding
    border.color: selected ? ink : "transparent"
    border.width: selected ? 1 : 0

    RowLayout {
        anchors { fill: parent; margins: TrainTheme.spacing }
        spacing: TrainTheme.spacing + 2
        Rectangle {
            implicitWidth: 32
            implicitHeight: width
            radius: width / 2
            color: TrainTheme.accent
            Text { anchors.centerIn: parent; text: row.entry.name.charAt(0); font.bold: true }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Text {
                Layout.fillWidth: true
                color: row.ink
                font { pixelSize: TrainTheme.textSize; bold: row.selected }
                elide: Text.ElideRight
                text: row.entry.name
            }
            Text {
                Layout.fillWidth: true
                color: row.ink
                opacity: 0.7
                font.pixelSize: TrainTheme.textSize - 2
                text: TrainTheme.description(row)
            }
        }
        Loader {
            sourceComponent: row.index % 3 ? toggle : level
            Component {
                id: toggle
                Switch {
                    checked: row.entry.enabled
                    onToggled: row.page.selection = row.index
                }
            }
            Component {
                id: level
                Slider { from: 0; to: 100; value: row.entry.value }
            }
        }
    }
}
