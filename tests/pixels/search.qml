import QtQuick
import QtQuick.Controls
Rectangle {
    width: 520; height: 154; color: "#f7f7f7"
    SearchField { id: a; x: 10; y: 8; width: 240; placeholderText: "Search" }
    SearchField { id: b; x: 268; y: 8; width: 240; text: "Meeting" }
    SearchField { id: c; x: 10; y: 78; width: 240; placeholderText: "Disabled"; enabled: false }
    SearchField { id: d; x: 268; y:78; width: 240; placeholderText: "Search"; text: "Calendar"; enabled: false }
}
