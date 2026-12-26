import QtQuick

Item {
    FontMetrics { id: metrics; font.pixelSize: 12 }
    property real advance: metrics.advanceWidth("888")
    property real ink: metrics.boundingRect("888").width
    property real measuredHeight: metrics.height
    Component.onCompleted: {
        const a = advance, b = ink, h = measuredHeight
        metrics.font.pixelSize = 36
        console.log(advance > a, ink > b, measuredHeight > h)
        console.log(metrics.advanceWidth("888") > a, metrics.boundingRect("888").width > b)
        Qt.quit()
    }
}
