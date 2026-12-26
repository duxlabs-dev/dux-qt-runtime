import QtQuick
import QtQuick.Controls

Window {
    id: win
    visible: true; width: 200; height: 200
    property var input: ["call report"]
    component Inner: Item { focus: true }
    // Buttons and sliders have another policy on macOS.
    property var platform: ["Button", "RangeSlider", "Slider", "MenuItem", "TabButton"]
    Item { id: place }
    Component { id: inner; Inner {} }
    function report() {
        for (const name of ["Control", "Pane", "Page", "Frame", "GroupBox", "ToolBar", "ScrollView", "Button", "TabButton",
                "ItemDelegate", "CheckDelegate", "RadioDelegate", "SwitchDelegate", "SwipeDelegate", "MenuItem", "MenuBar",
                "MenuBarItem", "MenuSeparator", "ToolSeparator", "Slider", "RangeSlider", "Dial", "SpinBox", "DoubleSpinBox", "ComboBox",
                "Label", "ProgressBar", "BusyIndicator", "PageIndicator", "ScrollBar", "Tumbler", "TabBar", "SwipeView", "StackView",
                "SplitView", "DialogButtonBox", "Container"]) {
            const o = Qt.createQmlObject(`import QtQuick.Controls.Basic; ${name} {}`, place)
            const i = inner.createObject(o)
            // Within a scope that doesn't have the focus itself.
            i.parent = o
            i.focus = true
            console.log(name, platform.includes(name) ? "" : o.focusPolicy, o.activeFocusOnTab, i.activeFocus)
            o.destroy()
        }
    }
}
