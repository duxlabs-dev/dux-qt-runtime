import QtQuick
import QtQuick.Controls.Basic
Item {
    ToolBar { id: tool; Item { implicitWidth: 54; implicitHeight: 16 } }
    TabButton { id: tab }
    TabBar { id: tabs; TabButton { } TabButton { } }
    MenuBarItem { id: entry }
    MenuBar { id: bar; Menu { } Menu { } }
    GroupBox { id: group; title: "Heading"; font.pixelSize: 16; Item { implicitWidth: 150; implicitHeight: 24 } }
    function report(c) {
        console.log(c.padding,c.horizontalPadding,c.verticalPadding,c.spacing,c.implicitWidth,c.implicitHeight,c.implicitBackgroundWidth,c.implicitBackgroundHeight)
    }
    Component.onCompleted: {
        report(tool); report(tab); report(tabs); report(tabs.itemAt(0)); report(entry); report(bar); report(bar.itemAt(0))
        console.log(group.padding,group.spacing,group.topPadding,group.implicitHeight,group.implicitLabelHeight,!!group.label)
        Qt.quit()
    }
}
