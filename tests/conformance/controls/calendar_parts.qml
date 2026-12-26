import QtQuick
import QtQuick.Controls.Basic
Item {
    CalendarModel { id:m; from:new Date(2023,10,23);to:new Date(2024,1,1) }
    MonthGrid { id:g;locale:Qt.locale("en_US");year:2024;month:Calendar.February }
    DayOfWeekRow {id:d; locale:Qt.locale("en_US")}
    WeekNumberColumn {id:w; locale:Qt.locale("en_US");year:2024;month:1}
    Component.onCompleted:{
        console.log(m.count,m.yearAt(2),m.monthAt(2),m.indexOf(2024,1),m.indexOf(new Date(2023,11,8)),m.indexOf(2025,0))
        console.log(g.month,g.year,g.title,g.spacing,g.padding,g.contentItem.children.length)
        console.log(d.spacing,d.padding,d.contentItem.children.length,w.spacing,w.padding,w.contentItem.children.length)
        Qt.quit()
    }
}
