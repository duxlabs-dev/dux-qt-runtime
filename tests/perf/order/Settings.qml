pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// A page of controls.
ScrollView {
    contentWidth: availableWidth
    ColumnLayout {
        width: parent.width
        GroupBox {
            title: "Looks"
            Layout.fillWidth: true
            GridLayout {
                columns: 2
                Label { text: "Dark" }
                Switch { checked: Colors.dark; onToggled: Colors.dark = checked }
                Label { text: "Size" }
                Slider { from: 10; to: 30; value: 14 }
                Label { text: "Font" }
                ComboBox { model: ["Sans", "Serif", "Mono"]; currentIndex: 1 }
                Label { text: "Count" }
                SpinBox { value: 4 }
                CheckBox { text: "Shadows"; checked: true }
                RadioButton { text: "Round" }
                ProgressBar { value: 0.6 }
                Button { text: "Reset"; onClicked: Colors.recent = [] }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: 8
            Repeater { model: 12; Pill { required property int index; text: "Choice " + index; icon: index % 2 ? "star" : ""; chosen: index === 3 } }
        }
        TextArea { Layout.fillWidth: true; wrapMode: TextArea.Wrap; text: "Several lines\nof a note that wraps where the area ends." }
    }
}
