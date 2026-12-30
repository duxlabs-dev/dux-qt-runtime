import QtQuick

Item {
    property list<int> nums: [2, 3]

    Component.onCompleted: {
        console.log([1, ...nums, 4])
        Qt.quit()
    }
}
