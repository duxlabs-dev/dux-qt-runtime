import QtQuick
import QtQuick.Controls.Fusion
Item {
    component Colored: Pane {
        palette.windowText: "purple"; palette.link: "lime"; palette.text: "red"; palette.base: "yellow"; palette.window: "orange"
        palette.highlight: "green"; palette.highlightedText: "blue"; palette.placeholderText: "pink"
    }
    Label { id: label }
    Label { id: offLabel; enabled: false }
    Label { id: ownLabel; palette.windowText: "red"; palette.link: "blue" }
    TextField { id: field }
    TextField { id: offField; enabled: false }
    TextField { id: ownField; palette.text: "red"; palette.base: "yellow"; palette.window: "orange" }
    TextArea { id: area }
    TextArea { id: offArea; enabled: false }
    Colored {
        Label { id: inLabel }
        TextField { id: inField }
        TextArea { id: inArea }
    }
    Component.onCompleted: {
        const labels = { label, offLabel, ownLabel, inLabel }
        for (const name in labels)
            console.log(name, labels[name].color, labels[name].linkColor)
        const fields = { field, offField, ownField, inField, area, offArea, inArea }
        for (const name in fields) {
            const f = fields[name]
            console.log(name, f.color, f.placeholderTextColor, f.selectionColor, f.selectedTextColor, f.background.color, f.background.border.color)
        }
        Qt.quit()
    }
}
