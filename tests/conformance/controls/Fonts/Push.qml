import QtQuick
import QtQuick.Templates as T

Item {
    property alias font: field.font
    property int size: 14
    T.Button { id: field; text: "a"; font.pixelSize: { console.log("  size"); return parent.size } }
}
