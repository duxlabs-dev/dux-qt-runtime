import QtQuick
import QtQuick.Controls.Basic
Item {
    CalendarModel {id: months;from: new Date(2024,10,1); to: new Date(2025,0,12)}
    Repeater {
        id:repeat; model:months
        delegate: Item { required property int month; required property int year }
    }
    Component.onCompleted:{
        console.log(repeat.count,repeat.itemAt(0).month,repeat.itemAt(2).year)
        months.to=new Date(2024,11,24)
        console.log(repeat.count,repeat.itemAt(1).month,repeat.itemAt(1).year)
        Qt.quit()
    }
}
