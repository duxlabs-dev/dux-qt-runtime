import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: win
    visible: true; width: 600; height: 500; title: "Panes"
    menuBar: MenuBar { height: 40; Menu { title: "&File"; Action { text: "&Open" } } Menu { title: "&Edit" } }
    header: ToolBar { height: 40; padding: 0; ToolButton { text: "Tool"; width: 40; height: 20 } }
    footer: TabBar { id: tabs; height: 40; TabButton { text: "A"; width: 40; height: 20 } TabButton { text: "B"; width: 40; height: 20 } }
    Pane { width: 100; height: 40; Label { text: "in pane"; width: 40; height: 20 } }
    Frame { y: 40; width: 100; height: 40; Label { text: "in frame"; width: 40; height: 20 } }
    GroupBox { y: 80; width: 100; height: 60; title: "Group"; Label { text: "in group"; width: 40; height: 10 } }
    GroupBox { y: 140; width: 100; height: 60; title: "Checked group"; Accessible.name: "own" }
    Page { y: 200; width: 100; height: 60; title: "Page"; header: Label { text: "page header"; width: 40; height: 10 } Label { text: "in page"; width: 40; height: 10 } }
    ScrollView { x: 100; width: 100; height: 40; contentWidth: 90; contentHeight: 200; Label { text: "in scroll view"; width: 40; height: 20 } }
    SwipeView { x: 100; y: 40; width: 100; height: 40; Label { text: "swipe 1" } Label { text: "swipe 2" } }
    StackView { x: 100; y: 80; width: 100; height: 40; initialItem: Label { text: "stacked" } }
    SplitView { x: 100; y: 120; width: 100; height: 40; Label { text: "left"; SplitView.preferredWidth: 40 } Label { text: "right" } }
    ButtonGroup { id: group }
    ToolSeparator { x: 200; width: 10; height: 40 }
    MenuSeparator { x: 200; y: 40; width: 40; height: 10 }
    Control { x: 200; y: 60; width: 40; height: 10; contentItem: Label { text: "in control" } }
    TabButton { x: 200; y: 100; text: "&Lone tab"; width: 60; height: 20 }
    MenuItem { x: 200; y: 120; text: "&Lone item"; checkable: true; width: 60; height: 20 }
    MenuItem { x: 200; y: 140; text: "With menu"; width: 60; height: 20 }
}
//! press A
//! press B
//! press Lone item
