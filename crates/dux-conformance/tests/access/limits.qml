import QtQuick
import QtQuick.Controls

Window {
    id: win
    visible: true; width: 400; height: 300; title: "Limits"
    component Part: Item { width: 20; height: 10 }
    Part { Accessible.role: Accessible.EditableText; Accessible.name: "secret"; Accessible.passwordEdit: true; property string text: "hidden" }
    TextInput { echoMode: TextInput.Password; Accessible.name: "password"; text: "abc"; width: 50; height: 10 }
    Part { Accessible.role: Accessible.ComboBox; Accessible.name: "marked"; Accessible.focused: true }
    Part { Accessible.role: Accessible.ComboBox; Accessible.name: "two states"; Accessible.checkStateMixed: true; Accessible.editable: true }
    Part { Accessible.role: Accessible.Slider; Accessible.name: "near"; property real value: 5; property real from: 0; property real to: 6; property real stepSize: 2 }
    Part { Accessible.role: Accessible.Slider; Accessible.name: "low"; property real value: 1; property real from: 0; property real to: 6; property real stepSize: 2 }
    Part { Accessible.role: Accessible.Slider; Accessible.name: "endless"; property real value: 5; property real stepSize: 2 }
    Part { Accessible.role: Accessible.Slider; Accessible.name: "whole"; property int value: 5; property int stepSize: 2 }
    Button { text: "With action"; width: 80; height: 20; action: Action { text: "Act"; Accessible.name: "Action name"; Accessible.description: "of the action"; onTriggered: console.log("triggered") } }
    Button { width: 80; height: 20; Accessible.name: "Own name"; action: Action { text: "Act"; Accessible.name: "Action name"; Accessible.description: "from action" } }
    Part { id: read; Accessible.role: Accessible.Button }
    Part { id: plain; Accessible.name: "plain" }
    Button { id: button; text: "&Read"; width: 80; height: 20 }
    CheckBox { id: check; text: "Tick"; checked: true; width: 80; height: 20 }
    QtObject { id: thing }
}
//! increase near
//! increase near
//! decrease low
//! decrease low
//! increase endless
//! increase whole
//! press Action name
//! e console.log(read.Accessible.focusable, read.Accessible.readOnly, read.Accessible.role, plain.Accessible.role, plain.Accessible.focusable)
//! e read.Accessible.role = Accessible.StaticText; console.log(read.Accessible.focusable, read.Accessible.readOnly)
//! e read.Accessible.role = Accessible.Pane; console.log(read.Accessible.focusable, read.Accessible.readOnly)
//! e console.log(plain.Accessible.stripHtml("<b>a</b> &amp; b<br>c"), plain.Accessible.announce("said"))
//! e thing.Accessible.name = "x"
