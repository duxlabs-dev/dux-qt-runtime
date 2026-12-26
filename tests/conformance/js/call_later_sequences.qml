import QtQml

QtObject {
    id: root
    property list<int> numbers: [1, 2, 3]
    property list<string> names: ["A", "B"]

    function append(words) {
        console.log("before", words.join())
        words.push("D")
        console.log("after", names.join())
    }

    Component.onCompleted: {
        Qt.callLater(append, names)
        Qt.callLater(xs => {
            console.log("numbers", xs.join())
            xs.push(9)
            console.log("after", numbers.join())
        }, numbers)
        names = ["C"]
        numbers[0] = 7
        numbers.pop()
        Qt.callLater(Qt.quit)
    }
}
