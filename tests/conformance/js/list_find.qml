import QtQuick

Item {
    property list<int> nums: [3,1,4,1]

    Component.onCompleted: {
        try { console.log(nums.find(n => n > 2), nums.findIndex(n => n > 2), nums.includes(1)) } catch (e) { console.log(String(e)) }
        console.log(nums, nums.length)
        Qt.quit()
    }
}
