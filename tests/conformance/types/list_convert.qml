import QtQuick

Item {
    property list<int> numbers: [1, 2]

    Component.onCompleted: {
        try { numbers = [3.8, "4", -1, true] } catch (e) { console.log(String(e)) }
        console.log(numbers, JSON.stringify(numbers))
        Qt.quit()
    }
}
