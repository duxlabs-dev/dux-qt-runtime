import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 400; height: 300; title: "Views"
    ListView { id: list; width: 100; height: 50; model: 9; clip: true; cacheBuffer: 0; delegate: Item { required property int index; width: 100; height: 20; Accessible.name: "Bare " + index } }
    ListView { x: 100; width: 100; height: 50; model: 2; delegate: Text { required property int index; text: index; width: 100; height: 20; Accessible.name: "Text " + index } }
    ListView {
        x: 200; width: 100; height: 50; model: 2; Accessible.role: Accessible.List; Accessible.name: "List"
        delegate: Item { required property int index; width: 100; height: 20; Accessible.role: Accessible.ListItem; Accessible.name: "Row " + index }
        header: Item { width: 100; height: 5 }
        footer: Item { width: 100; height: 5 }
        highlight: Rectangle {}
    }
    ListView { x: 300; width: 100; height: 50; model: 2; delegate: Rectangle { width: 100; height: 20; Accessible.name: "Framed"; Button { text: "In row"; width: 50; height: 10 } } }
    GridView { y: 60; width: 100; height: 50; cellWidth: 50; cellHeight: 50; model: 2; delegate: Item { width: 50; height: 50; Accessible.name: "Cell" } }
    PathView { x: 100; y: 60; width: 100; height: 50; model: 2; path: Path { startX: 0; PathLine { x: 100; y: 0 } } delegate: Item { width: 50; height: 50 } }
    Repeater { model: 2; Item { x: 200; y: 60; width: 50; height: 50 } }
    Column { x: 300; y: 60; Repeater { model: 2; Text { text: "repeated"; Accessible.name: "Rep"; width: 50; height: 10 } } }
    Loader { y: 120; sourceComponent: Item { width: 10; height: 10; Accessible.name: "loaded" } }
    Flickable { y: 140; width: 50; height: 50; contentHeight: 100; Item { width: 10; height: 90; Accessible.name: "content" } }
    MouseArea { y: 200; width: 10; height: 10; onClicked: console.log("clicked") }
    FocusScope { y: 210; width: 10; height: 10; Rectangle { width: 5; height: 5; Accessible.role: Accessible.Button; Accessible.name: "scoped"; focus: true } }
}
//! e list.contentY = 60
