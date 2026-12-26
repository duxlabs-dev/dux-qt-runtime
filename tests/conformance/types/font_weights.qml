// The weight of a font's text: on the old scale up to 15 fields, on the new one from 16 on.
import QtQuick
Item {
    property font value
    function weight(text) {
        value = Qt.font({ family: "none", weight: 200 })
        value = text
        return value.weight
    }
    function fields(count, weight) {
        return ["Demo", 10, -1, 5, weight, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1].slice(0, count).join(",")
    }
    Component.onCompleted: {
        const weights = [0, 6, 25, 50, 57, 60, 63, 69, 75, 78, 87, 99, 400, 700]
        for (const count of [10, 11, 13, 15])
            console.log(count, weights.map(w => weight(fields(count, w))))
        console.log(16, [1, 57, 63, 400, 1000].map(w => weight(fields(16, w))))
        Qt.quit()
    }
}
