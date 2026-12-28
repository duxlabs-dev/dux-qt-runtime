import QtQuick

Item {
    TextMetrics {
        id: metrics
        font.family: "Google Sans Flex"
        font.pixelSize: 14
    }

    Component.onCompleted: {
        for (let text of ["1", "M", "Mr", "MW", "  ", " f", "Hey", "Hello", "i", "j", "t",
                          "1:30 PM", "12:00 A", "12:00 AM", "10:00 AM", "10:00", "12:00", "Today", "9", "59"]) {
            metrics.text = text
            console.log(text, metrics.boundingRect.x, metrics.width, metrics.tightBoundingRect.x, metrics.tightBoundingRect.width)
        }
        Qt.quit()
    }
}
