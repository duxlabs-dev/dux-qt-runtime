import QtQuick
import QtQuick.Templates as T

Item {
    property alias font: field.font
    property int size: 14
    T.TextField { id: field; font.pixelSize: { console.log("  size"); return parent.size } }
}
