import QtQuick
import QtQuick.Templates as T
T.Control {
    id: row
    locale: Qt.locale()
    spacing: 6
    property var source: days()
    function days() {
        let list = []
        for (let j = 0; j < 7; ++j) {
            let n = (locale.firstDayOfWeek + j) % 7
            list.push({day: n, longName: locale.dayName(n), shortName: locale.dayName(n, Locale.ShortFormat), narrowName: locale.dayName(n, Locale.NarrowFormat)})
        }
        return list
    }
    property Component delegate: Text {
        required property var modelData
        text: modelData.shortName
        horizontalAlignment: Text.AlignHCenter
        width: (row.availableWidth - row.spacing * 6) / 7
    }
    contentItem: Row {
        spacing: row.spacing
        Repeater { model: row.source; delegate: row.delegate }
    }
}
