import QtQuick
import "enum_file"

Item {
    Part { id: p }
    Component.onCompleted: {
        console.log(Part.Low, Part.High, typeof Part.Level, p.level)
        Qt.quit()
    }
}
