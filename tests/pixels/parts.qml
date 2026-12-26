import QtQuick
import QtQuick.Controls
Rectangle {
    width: 660; height: 236; color:"#f7f7f7"
    PageIndicator { x: 10; y: 10; count: 5; currentIndex: 2 }
    ToolSeparator { x: 140; y: 10 }
    ToolSeparator { x: 170; y: 10; orientation: Qt.Horizontal }
    ScrollIndicator { x: 230; y: 10; active: true; height: 100; position: 0.3; size: 0.25 }
    Dial { x: 260; y: 10; value: 0.35 }
    GroupBox { x: 370; y: 10; width: 130; height: 80; title: "Agenda" }
    Frame { x: 510; y:10; width: 130; height: 80 }
    ToolBar {x: 10; y: 130; width: 210}
    CheckDelegate {x: 260; y: 130; text: "Check"; checked: true}
    SwipeDelegate {x: 430; y: 130; text: "Edit"}
    MenuSeparator {x: 430; y: 186}
    PageIndicator {x: 10; y: 185}
}
