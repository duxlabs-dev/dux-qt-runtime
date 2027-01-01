import QtQuick

Item {
    property list<int> nums: [3,1,4,1]
    property list<string> words: ["bb", "a", "cc", "d", "ee", "f"]
    property list<var> mixed: [5, 14, "3", 12, 7, 21]

    Component.onCompleted: {
        try { console.log(nums.sort((a,b) => a-b), nums.reverse()) } catch (e) { console.log(String(e)) }
        console.log(nums, nums.length)
        // Lists of values sort stably, arrays don't.
        words.sort((a, b) => a.length < b.length ? -1 : 1)
        mixed.sort((a, b) => a % 2 - b % 2)
        console.log(words.join(), mixed.join(), [5, 14, "3", 12, 7, 21].sort((a, b) => a % 2 - b % 2).join())
        mixed.sort((a, b) => a > b)
        console.log(mixed.join())
        mixed.sort((a, b) => { if (mixed.length < 7) mixed.push("new"); return a - b })
        console.log(mixed.join())
        Qt.quit()
    }
}
