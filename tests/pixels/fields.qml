import QtQuick
import QtQuick.Controls

Rectangle {
    width: 530; height: 190
    color: "#f7f7f7"
    TextField { x: 10; y: 16; width: 160; placeholderText: "Title" }
    TextField { x: 182; y: 16; width: 160; placeholderText: "Title"; text: "Planning" }
    TextField { x: 354; y: 16; width: 160; text: "Disabled"; enabled: false }
    TextArea { x: 10; y: 96; width: 160; height: 80; placeholderText: "Description" }
    TextArea { x: 182; y: 96; width: 160; height: 80; text: "Meeting\nnotes" }
    TextArea { x: 354; y: 96; width: 160; height: 80; placeholderText: "Agenda"; text: "Follow-up" }
}
