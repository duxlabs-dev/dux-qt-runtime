import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// What an empty layout asks for counts as far as the items before it let it, and one that comes later can ask for more.
// A layout with something in it never wants more than that can fill, whatever width it was given.
Window {
    id: root
    visible: true
    width: 400; height: 300
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    component F: B { Layout.fillHeight: true }
    component N: RowLayout { height: 120 }
    Item {
        id: box
        RowLayout { B { } N { } }
        RowLayout { F { } N { } }
        RowLayout { F { Layout.preferredHeight: 50 } N { } }
        RowLayout { F { Layout.preferredHeight: 50 } B { } N { } }
        RowLayout { F { Layout.preferredHeight: 50 } N { Layout.preferredHeight: 70 } }
        RowLayout { F { Layout.preferredHeight: 50 } B { } N { Layout.preferredHeight: 70 } }
        RowLayout { F { Layout.preferredHeight: 50; Layout.maximumHeight: 90 } N { } }
        RowLayout { F { Layout.preferredHeight: 50; Layout.maximumHeight: 90 } B { } N { } }
        RowLayout { F { Layout.preferredHeight: 50 } N { Layout.fillHeight: false } }
        RowLayout { F { Layout.preferredHeight: 50 } N { Layout.alignment: Qt.AlignCenter } }
        RowLayout { F { Layout.preferredHeight: 50 } N { Layout.fillWidth: true; Layout.alignment: Qt.AlignCenter } }
        RowLayout { F { Layout.preferredHeight: 50 } B { Layout.preferredHeight: 15; Layout.margins: 1.5 } N { } }
        RowLayout { F { Layout.preferredHeight: 50 } N { } B { } }
        RowLayout { N { } F { Layout.preferredHeight: 50 } }
    RowLayout { spacing: 0; layoutDirection: Qt.RightToLeft
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120; spacing: 12; Layout.fillWidth: true; Layout.alignment: Qt.AlignCenter }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
      Repeater { model: 2; B { width: 25; Layout.preferredHeight: 15 } } }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120; Layout.fillWidth: true }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
      Repeater { model: 2; B { width: 25; Layout.preferredHeight: 15 } } }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120;  }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
      Repeater { model: 2; B { width: 25; Layout.preferredHeight: 15 } } }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120; Layout.fillWidth: true }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
       }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120; spacing: 12 }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
       }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120; Layout.alignment: Qt.AlignCenter }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
       }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120;  }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
       }
    RowLayout { spacing: 0; 
      B { implicitWidth: 100; width: 7; height: 7 }
      RowLayout { height: 120;  }
      B { Layout.fillHeight: true; Layout.preferredHeight: 50 }
      B { } }
    RowLayout { RowLayout { height: 120 } B { } B { Layout.fillHeight: true; Layout.preferredHeight: 50 } }
    RowLayout { B { } RowLayout { height: 120 } B { implicitHeight: 40 } }
    RowLayout { B { } RowLayout { height: 120 } B { Layout.fillHeight: true; Layout.preferredHeight: 50 } RowLayout { height: 80 } }
    RowLayout { B { } RowLayout { height: 30 } B { implicitHeight: 40 } RowLayout { height: 80 } }
        ColumnLayout { ColumnLayout { width: 33.5; B { implicitWidth: 0; Layout.preferredWidth: 0 } } }
        ColumnLayout { ColumnLayout { width: 33.5; B { implicitWidth: 0 } } }
        ColumnLayout { ColumnLayout { width: 33.5; B { implicitWidth: 0; Layout.fillWidth: true } } }
        ColumnLayout { ColumnLayout { height: 33.5; B { implicitHeight: 0 } } B { } }
        ColumnLayout { StackLayout { width: 33.5; height: 9 } B { } }
    }
    Timer {
        interval: 80; running: true
        onTriggered: {
            Array.from(box.children).forEach((l, n) => console.log(n, l.width, l.height, l.implicitWidth, l.implicitHeight, "|", Array.from(l.children).map(x => [x.x, x.y, x.width, x.height].join(",")).join(" ")))
            Qt.quit()
        }
    }
}
