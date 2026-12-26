import QtQuick
import QtQuick.Templates as T
T.Control {
    id: column
    locale: Qt.locale()
    spacing: 6
    property int month: new Date().getMonth()
    property int year: new Date().getFullYear()
    property var source: weeks()
    function weeks() {
        let list = []
        let start = new Date(year, month, 1)
        let skip = (start.getDay() - locale.firstDayOfWeek + 7) % 7 || 7
        for (let i = 0; i < 6; ++i) {
            let d = new Date(year, month, 1 - skip + i * 7)
            d.setDate(d.getDate() + (4 - d.getDay() + 7) % 7)
            list.push({weekNumber: Math.floor((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - Date.UTC(d.getFullYear(), 0, 1)) / 604800000) + 1})
        }
        return list
    }
    property Component delegate: Text {
        required property var modelData
        text: modelData.weekNumber
        height: (column.availableHeight - column.spacing * 5) / 6
        verticalAlignment: Text.AlignVCenter
    }
    contentItem: Column {
        spacing: column.spacing
        Repeater { model: column.source; delegate: column.delegate }
    }
}
