import QtQuick

Item {
    property list<int> nums: [1,2,3]

    Component.onCompleted: {
        nums.length = 5
        console.log(nums)
        nums[7] = 10
        console.log(nums, nums.length)
        Qt.quit()
    }
}
