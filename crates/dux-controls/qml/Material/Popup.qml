import QtQuick
import Dux.Controls.Material as Base

Base.Popup {
    enter: Transition {
        NumberAnimation { property: "scale"; from: 0.9; to: 1; duration: 220; easing.type: Easing.OutQuint }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150; easing.type: Easing.OutCubic }
    }
    exit: Transition {
        NumberAnimation { property: "scale"; from: 1; to: 0.9; duration: 220; easing.type: Easing.OutQuint }
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 150; easing.type: Easing.OutCubic }
    }
}
