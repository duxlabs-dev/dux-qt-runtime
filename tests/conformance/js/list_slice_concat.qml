import QtQuick

Item {
    property list<int> nums: [3,1,4,1]

    Component.onCompleted: {
        try { console.log(nums.slice(-2), nums.concat([7, 8])) } catch (e) { console.log(String(e)) }
        console.log(nums, nums.length)
        Qt.quit()
    }
}
