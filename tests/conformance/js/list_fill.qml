import QtQuick

Item {
    property list<int> nums: [3,1,4,1]

    Component.onCompleted: {
        try { console.log(nums.fill(7, 1, 3), nums.copyWithin(0, 2)) } catch (e) { console.log(String(e)) }
        console.log(nums, nums.length)
        Qt.quit()
    }
}
