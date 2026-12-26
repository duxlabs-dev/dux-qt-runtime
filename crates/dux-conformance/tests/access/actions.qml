import QtQuick

Window {
    id: win
    visible: true; width: 400; height: 300; title: "Main"
    component Part: Item { width: 20; height: 10 }

    Part {
        Accessible.role: Accessible.Button; Accessible.name: "both"
        Accessible.onPressAction: console.log("press")
        Accessible.onToggleAction: console.log("toggle")
        signal clicked
        onClicked: console.log("clicked")
    }
    Part { Accessible.role: Accessible.Button; Accessible.name: "clicked"; signal clicked; onClicked: console.log("clicked") }
    Part { Accessible.role: Accessible.Button; Accessible.name: "handler"; function accessiblePressAction() { console.log("fn press") } }
    Part { Accessible.role: Accessible.Button; Accessible.name: "nothing" }
    Part { id: box; Accessible.role: Accessible.CheckBox; Accessible.name: "box"; property bool checked: false; onCheckedChanged: console.log("checked", checked) }
    Part { id: bound; Accessible.role: Accessible.CheckBox; Accessible.name: "bound"; Accessible.checked: on; property bool on: false; Accessible.onPressAction: { console.log("press"); on = !on } Accessible.onToggleAction: { console.log("toggle"); on = !on } }
    Part { Accessible.role: Accessible.RadioButton; Accessible.name: "radio"; property bool checked: false; onCheckedChanged: console.log("checked", checked) }
    Part {
        Accessible.role: Accessible.Slider; Accessible.name: "slider"
        property real value: 3; property real minimumValue: 1; property real maximumValue: 6; property real stepSize: 2
        Accessible.onIncreaseAction: console.log("increase")
        Accessible.onDecreaseAction: console.log("decrease")
        onValueChanged: console.log("value", value)
    }
    Part {
        Accessible.role: Accessible.Slider; Accessible.name: "bare"
        property real value: 3; property real minimumValue: 1; property real maximumValue: 6; property real stepSize: 2
        onValueChanged: console.log("value", value)
    }
    Part {
        Accessible.role: Accessible.Pane; Accessible.name: "pages"
        Accessible.onScrollUpAction: console.log("up")
        Accessible.onScrollDownAction: console.log("down")
        Accessible.onScrollLeftAction: console.log("left")
        Accessible.onScrollRightAction: console.log("right")
        Accessible.onNextPageAction: console.log("next")
        Accessible.onPreviousPageAction: console.log("previous")
        Accessible.onShowOnScreenAction: console.log("show")
    }
    Part { Accessible.role: Accessible.Button; Accessible.name: "off"; enabled: false; Accessible.onPressAction: console.log("press off") }
    TextInput { id: input; font.pixelSize: 13; Accessible.name: "input"; text: "abc"; width: 50; height: 20; onTextEdited: console.log("edited"); onTextChanged: console.log("text", text); onActiveFocusChanged: console.log("focus", activeFocus) }
    TextEdit { font.pixelSize: 13; Accessible.name: "edit"; text: "abc"; width: 50; height: 20; onTextChanged: console.log("text", text) }
    TextInput { font.pixelSize: 13; Accessible.name: "fixed"; readOnly: true; text: "abc"; width: 50; height: 20 }
    Flickable {
        id: flick
        x: 100; width: 50; height: 50; contentHeight: 500; contentWidth: 50
        onContentYChanged: Qt.callLater(() => console.log("contentY", contentY))
        Part { y: 200; Accessible.role: Accessible.Button; Accessible.name: "far"; Accessible.onShowOnScreenAction: console.log("show far") }
        Part { y: 300; Accessible.role: Accessible.Button; Accessible.name: "far without" }
    }
}
//! press both
//! toggle both
//! press clicked
//! press handler
//! press nothing
//! press box
//! toggle box
//! press bound
//! toggle bound
//! press radio
//! toggle radio
//! increase slider
//! decrease slider
//! value slider 5
//! increase bare
//! decrease bare
//! value bare 5
//! value bare 9
//! up pages
//! down pages
//! left pages
//! right pages
//! next pages
//! previous pages
//! show pages
//! press off
//! focus both
//! focus input
//! text input new text
//! text edit new text
//! show far
