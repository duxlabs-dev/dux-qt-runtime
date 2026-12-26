import QtQuick
import QtQuick.Layouts
Window {
    width: 400; height: 400; visible: true
    component Cell: Item { implicitWidth: 30; implicitHeight: 20 }
    component Filling: Cell { Layout.fillWidth: true }
    component Row: FlexboxLayout { width: 200; height: 100 }
    Item {
        id: all
        Row { objectName: "one"; Filling { Layout.maximumWidth: 50 } }
        Row { objectName: "first"; Filling { Layout.maximumWidth: 50 } Filling {} Filling {} }
        Row { objectName: "two"; Filling { Layout.maximumWidth: 35 } Filling { Layout.maximumWidth: 70 } Filling {} }
        Row { objectName: "last"; Filling {} Filling { Layout.maximumWidth: 70 } Filling { Layout.maximumWidth: 35 } }
        Row { objectName: "last at the end"; justifyContent: FlexboxLayout.JustifyEnd; Filling {} Filling { Layout.maximumWidth: 70 } Filling { Layout.maximumWidth: 35 } }
        Row { objectName: "end"; justifyContent: FlexboxLayout.JustifyEnd; Filling { Layout.maximumWidth: 50 } Cell {} }
        Row { objectName: "center"; justifyContent: FlexboxLayout.JustifyCenter; Filling { Layout.maximumWidth: 50 } Filling { Layout.maximumWidth: 70 } }
        Row { objectName: "between"; justifyContent: FlexboxLayout.JustifySpaceBetween; Filling { Layout.maximumWidth: 50 } Cell {} Cell {} }
        Row { objectName: "unlimited"; justifyContent: FlexboxLayout.JustifyEnd; Filling { Layout.maximumWidth: 35 } Filling {} }
        Row { objectName: "gaps"; gap: 10; Filling { Layout.maximumWidth: 50 } Filling {} }
        Row { objectName: "unequal"; Filling {} Filling { implicitWidth: 60; Layout.maximumWidth: 80 } }
        Row {
            objectName: "wrapped"; wrap: FlexboxLayout.Wrap
            Filling { implicitWidth: 90; Layout.maximumWidth: 95 } Filling { implicitWidth: 90 }
            Filling { implicitWidth: 90; Layout.maximumWidth: 95 }
        }
        Row { objectName: "column"; direction: FlexboxLayout.Column; Cell { Layout.fillHeight: true; Layout.maximumHeight: 50 } Cell { Layout.fillHeight: true } }
    }
    Timer {
        interval: 50; running: true
        onTriggered: {
            for (const row of all.children)
                console.log(row.objectName, ...row.children.map(c => [c.x, c.y, c.width, c.height].join("/")))
            Qt.quit()
        }
    }
}
