import QtQuick

Item {
    property list<int> nums: [3,1,4,1]

    Component.onCompleted: {
        try { console.log(nums.shift(), nums.unshift(4, 7)) } catch (e) { console.log(String(e)) }
        console.log(nums, nums.length)
        Qt.quit()
    }
}
