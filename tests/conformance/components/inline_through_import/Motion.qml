import QtQuick
QtObject {
    component Tint: QtObject { property color ink: "red"; property int time: 80 }
    component Deep: Tint { time: 200 }
    enum Kind { Slow, Fast }
}
