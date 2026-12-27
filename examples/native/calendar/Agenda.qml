import QtQuick
import qs.Common
import qs.Services
import Companion

AgendaList {
    id: root

    property date displayDate: new Date()
    property date today: new Date()
    property string selectedEventKey: ""
    property var selectedEventKeys: []
    readonly property int daysAhead: 14

    property int revision: 0
    readonly property var agenda: {
        revision;
        return Array.from({
            "length": daysAhead
        }, (_, ahead) => new Date(displayDate.getFullYear(), displayDate.getMonth(), displayDate.getDate() + ahead)).map(date => ({
                    "date": date,
                    "events": DankCalService.eventsForDay(date)
                })).filter(day => day.events.length > 0);
    }

    signal eventClicked(var event, int modifiers)
    signal eventContextRequested(var event, var anchorItem, real x, real y)
    signal dayContextRequested(date day, var anchorItem, real x, real y)

    function dayLabel(date) {
        const midnight = new Date(today.getFullYear(), today.getMonth(), today.getDate());
        switch (Math.round((date - midnight) / 86400000)) {
        case 0:
            return I18n.tr("Today", "agenda section header for the current day");
        case 1:
            return I18n.tr("Tomorrow", "agenda section header for the next day");
        default:
            return SettingsData.formatDate(date, "dddd, MMM d");
        }
    }

    function lengthLabel(event) {
        const minutes = event.allDay ? 0 : Math.round((event.end - event.start) / 60000);
        if (minutes <= 0)
            return "";
        const hours = Math.floor(minutes / 60);
        const rest = minutes % 60;
        if (hours === 0)
            return I18n.tr("%1m", "event duration in minutes on agenda card, %1 is minutes").arg(rest);
        if (rest === 0)
            return I18n.tr("%1h", "event duration in hours on agenda card, %1 is hours").arg(hours);
        return I18n.tr("%1h%2m", "event duration on agenda card, %1 is hours and %2 is minutes").arg(hours).arg(rest);
    }

    function card(event) {
        return {
            "key": DankCalService.eventKey(event),
            "title": event.title,
            "time": event.allDay ? I18n.tr("All day", "time column label for all-day events on agenda card") : SettingsData.formatTime(event.start),
            "length": lengthLabel(event),
            "place": event.location,
            "note": DankCalService.descriptionPreview(event).split("\n").slice(0, 2).join("\n"),
            "calendar": event.calendar,
            "color": event.color,
            "others": (event.mergedFrom ?? []).slice(0, 3).map(other => other.color),
            "reply": event.myResponse
        };
    }

    activeFocusOnTab: true
    theme: Theme
    fade: Theme.spacingXL
    selected: selectedEventKeys.concat(selectedEventKey)
    notice: DankCalService.connected ? I18n.tr("Nothing scheduled in the next %1 days", "agenda empty state, %1 is the number of days ahead").arg(daysAhead) : I18n.tr("Waiting for the %1 daemon...", "agenda placeholder while the daemon is not connected, %1 is the daemon name").arg("dankcalendar")
    days: agenda.map(day => ({
                "key": Qt.formatDate(day.date, "yyyy-MM-dd"),
                "label": dayLabel(day.date),
                "events": day.events.map(card)
            }))

    onSelectedEventKeyChanged: Qt.callLater(() => reveal(selectedEventKey))
    onEventPressed: (day, index, modifiers) => eventClicked(agenda[day].events[index], modifiers)
    onEventAsked: (day, index, x, y) => eventContextRequested(agenda[day].events[index], root, x, y)
    onDayAsked: (day, x, y) => dayContextRequested(agenda[day].date, root, x, y)

    Connections {
        target: DankCalService
        function onEventsUpdated() {
            root.revision++;
        }
    }
}
