// A list becomes a number by its text, which for one of true or of a date isn't a number.
import QtQuick
QtObject {
    id: root
    property point p
    property list<bool> yes: [true]
    property list<date> dates: [new Date(5)]
    property list<real> seven: [7]
    property list<string> eight: ["8"]
    function write(value) { p.x = 1; try { p.x = value } catch (e) { return String(e) } return p.x }
    Component.onCompleted: {
        console.log("written", [[true], root.yes, root.dates, [new Date(5)], root.seven, root.eight, [[true]], [null], [], [1, 2]].map(v => write(v)))
        console.log("given", Qt.point(root.yes, root.dates), Qt.point(root.seven, root.eight))
        console.log("Number", Number(root.yes), Number(root.seven))
        Qt.quit()
    }
}
