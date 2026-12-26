import QtQuick
import QtQuick.Templates as T
T.Control {
    id: grid
    locale: Qt.locale()
    spacing: 6
    property int month: new Date().getMonth()
    property int year: new Date().getFullYear()
    property string title: locale.standaloneMonthName(month) + " " + year
    property var source: dates()
    signal pressed(date date)
    signal released(date date)
    signal clicked(date date)
    signal pressAndHold(date date)
    function dates() {
        let first = new Date(year, month, 1)
        let leading = (first.getDay() - locale.firstDayOfWeek + 7) % 7 || 7
        let now = new Date()
        let result = []
        for (let i = 0; i < 42; ++i) {
            let d = new Date(year, month, 1 - leading + i)
            result.push({ date: d, day: d.getDate(), month: d.getMonth(), year: d.getFullYear(),
                          today: now.toDateString() === d.toDateString(), dayOfWeek: d.getDay() })
        }
        return result
    }
    property Component delegate: Text {
        required property var modelData
        text: modelData.day
        opacity: modelData.month === grid.month ? 1 : 0.4
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        width: (grid.availableWidth - grid.spacing * 6) / 7
        height: (grid.availableHeight - grid.spacing * 5) / 6
        MouseArea {
            anchors.fill: parent
            onPressed: grid.pressed(parent.modelData.date)
            onReleased: grid.released(parent.modelData.date)
            onClicked: grid.clicked(parent.modelData.date)
            onPressAndHold: grid.pressAndHold(parent.modelData.date)
        }
    }
    contentItem: Grid {
        columns: 7
        spacing: grid.spacing
        Repeater { model: grid.source; delegate: grid.delegate }
    }
}
