import QtQuick
import QtQuick.Controls.impl
MonthRange {
    property date from: new Date("0001-01-01T00:00:00")
    property date to: new Date(275759, 8, 25)
    _firstMonth: from.getFullYear() * 12 + from.getMonth()
    _lastMonth: to.getFullYear() * 12 + to.getMonth()
    function monthAt(index) { return (_firstMonth + index) % 12 }
    function yearAt(index) { return Math.floor((_firstMonth + index) / 12) }
    function indexOf(year, month) {
        if (month === undefined)
            return year.getFullYear() * 12 + year.getMonth() - _firstMonth
        return year * 12 + month - _firstMonth
    }
}
