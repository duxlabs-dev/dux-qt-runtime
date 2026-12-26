import QtQuick

Window {
    id: win
    width: 200; height: 100; visible: true
    property var input: ["click 10 10", "click 60 10", "click 110 10", "wheel 60 10 0 120", "key Tab", "key Tab", "key Tab"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    contentItem.objectName: "content"
    MouseArea { objectName: "none"; width: 50; height: 50 }
    MouseArea { objectName: "click"; x: 50; width: 50; height: 50; focusPolicy: Qt.ClickFocus }
    MouseArea { objectName: "strong"; x: 100; width: 50; height: 50; focusPolicy: Qt.StrongFocus }
    Item { objectName: "tab"; focusPolicy: Qt.TabFocus; width: 5; height: 5; Component.onCompleted: console.log(activeFocusOnTab, focusPolicy, Qt.StrongFocus, Qt.WheelFocus, Qt.NoFocus) }
    Item { id: on; objectName: "on"; activeFocusOnTab: true; Component.onCompleted: console.log(focusPolicy) }
}
