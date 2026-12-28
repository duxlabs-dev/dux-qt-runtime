pragma Singleton
import QtQuick

QtObject {
    readonly property string family: Qt.application.font.family
    property bool dusk: true
    readonly property color paper: dusk ? "#202637" : "#fcf8f2"
    readonly property color background: dusk ? "#141927" : "#f1ede5"
    readonly property color ink: dusk ? "#fcf6ef" : "#242838"
    readonly property color muted: dusk ? "#b3b9cb" : "#5c6371"
    readonly property color accent: dusk ? "#f8b884" : "#a44521"
    readonly property color track: dusk ? "#394054" : "#dad5ce"
    property string query: ""
    property int minutes: 18
    function switchPalette() { dusk = !dusk }
}
