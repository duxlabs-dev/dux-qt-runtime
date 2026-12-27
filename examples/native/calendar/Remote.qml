import QtQuick
import qs.Common
import qs.Services
import Companion

RemoteView {
    id: root

    property int answers: 0
    readonly property date today: new Date()

    function dayAt(index) {
        return new Date(today.getFullYear(), today.getMonth(), today.getDate() + index);
    }

    function show(text) {
        ToastService.show(text, {
            "actionLabel": "Answer",
            "duration": 60000,
            "action": () => root.answers++
        });
    }

    activeFocusOnTab: true
    theme: Theme
    month: Qt.formatDate(DankCalService.focusDate, "MMMM yyyy")
    view: SettingsData.lastView
    days: Array.from({
        "length": 366
    }, (_, i) => Qt.formatDate(dayAt(i), "ddd d MMMM yyyy")).join("\n")
    reply: answers === 0 ? "No answer from the calendar yet" : "Answers from the calendar: " + answers

    onViewRequested: view => DankCalService.windowActionRequested("show", view)
    onMessageSent: message => show(message || "An empty message")
    onDayChosen: index => DankCalService.newEventRequested(Qt.formatDate(dayAt(index), "yyyy-MM-ddT09:00:00"))

    Component.onCompleted: show("This bar is a native piece")
}
