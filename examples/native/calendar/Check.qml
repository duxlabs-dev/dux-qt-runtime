import QtQuick
import QtTest
import Quickshell
import qs.Common
import qs.DCommon.Common as Shared
import qs.Modules
import qs.Services

ShellRoot {
    id: root

    readonly property string pictures: Quickshell.env("CHECK_PICTURES")

    function find(item, matches) {
        if (matches(item))
            return item;
        for (const child of item.children) {
            const found = find(child, matches);
            if (found)
                return found;
        }
        return null;
    }

    function event(id, day, hour, minutes, fields) {
        const today = new Date();
        const start = new Date(today.getFullYear(), today.getMonth(), today.getDate() + day, hour);
        return Object.assign({
            "id": id,
            "uid": id,
            "calendarId": "work",
            "title": id,
            "start": start,
            "end": new Date(start.getTime() + minutes * 60000),
            "allDay": false,
            "location": "",
            "description": "",
            "status": "confirmed",
            "attendees": [],
            "recurrence": []
        }, fields);
    }

    function invited(status) {
        return {
            "organizer": {
                "email": "host@example.org"
            },
            "attendees": [
                {
                    "email": "me@example.org",
                    "status": status
                }
            ]
        };
    }

    function fill(events) {
        DankCalService.events = events;
        DankCalService.eventsUpdated();
    }

    function sample() {
        const shared = {
            "title": "Planning",
            "uid": "planning"
        };
        const long = "A title that goes on for so long that it needs a second line and then still has more to say about the matter than there is room for in the card";
        return [event("Holiday", 0, 0, 1440, {
                "allDay": true,
                "calendarId": "home"
            }), event("Release review", 0, 10, 90, {
                "location": "Room 4",
                "description": "<p>Bring the <b>numbers</b>.</p><p>Second line</p><p>Third line</p>"
            }), event("planning-1", 0, 13, 45, shared), event("planning-2", 0, 13, 45, Object.assign({
                "calendarId": "home"
            }, shared)), event("Maybe", 1, 9, 30, invited("tentative")), event("Please reply", 1, 11, 30, invited("needs-action")), event("Not for me", 1, 12, 30, invited("declined")), event("Long", 3, 9, 60, {
                "title": long
            }), event("Far away", 12, 9, 60, {})];
    }

    Component.onCompleted: {
        Quickshell.watchFiles = false;
        Shared.Style.theme = Theme;
        Shared.Style.settings = SettingsData;
        Shared.I18n.backend = I18n;
        Shared.Paths.backend = Paths;
        Shared.Log.backend = Log;
        SettingsData.lastView = "agenda";
        SettingsData.mergeDuplicateEvents = true;
        DankCalService.accounts = [
            {
                "id": "me@example.org",
                "kind": "google"
            }
        ];
        DankCalService.calendars = [
            {
                "id": "work",
                "accountId": "me@example.org",
                "name": "Work",
                "color": "#7287fd"
            },
            {
                "id": "home",
                "accountId": "me@example.org",
                "name": "Home",
                "color": "#fab387"
            }
        ];
        root.fill(root.sample());
        loader.active = true;
    }

    LazyLoader {
        id: loader

        CalendarWindow {}
    }

    // QtTest quits with 0 once no case is open.
    TestCase {
        when: false
    }

    TestCase {
        id: test

        property var agenda: null
        property int passed: 0

        name: "Agenda"
        when: loader.item !== null && loader.item.backingWindowVisible

        onCompletedChanged: Qt.exit(passed === 5 ? 0 : 1)

        SignalSpy {
            id: clicked
            target: test.agenda
            signalName: "eventClicked"
        }

        SignalSpy {
            id: asked
            target: test.agenda
            signalName: "eventContextRequested"
        }

        SignalSpy {
            id: dayAsked
            target: test.agenda
            signalName: "dayContextRequested"
        }

        function save(name) {
            wait(400);
            if (root.pictures !== "")
                grabImage(loader.item.contentItem).save(`${root.pictures}/${name}.png`);
        }

        function initTestCase() {
            tryVerify(() => agenda = root.find(loader.item.contentItem, item => item.daysAhead === 14));
            save("agenda");
        }

        function test_1_presses() {
            mouseMove(agenda, 300, 60);
            save("hover");
            mouseClick(agenda, 300, 60, Qt.LeftButton, Qt.ControlModifier);
            tryCompare(clicked, "count", 1);
            compare(clicked.signalArguments[0][0].title, "Holiday");
            compare(clicked.signalArguments[0][1] & Qt.ControlModifier, Qt.ControlModifier);
            save("selected");
            passed++;
        }

        function test_2_menus() {
            mouseClick(agenda, 300, 60, Qt.RightButton);
            tryCompare(asked, "count", 1);
            const [event, anchor, x, y] = asked.signalArguments[0];
            compare(event.title, "Holiday");
            const at = anchor.mapToItem(agenda, x, y);
            compare([at.x, at.y], [300, 60]);
            save("menu");
            mouseClick(agenda, 600, 10);
            wait(400);
            mouseClick(agenda, 20, 10, Qt.RightButton);
            tryCompare(dayAsked, "count", 1);
            compare(dayAsked.signalArguments[0][0].getDate(), new Date().getDate());
            wait(400);
            mouseClick(agenda, 600, 10);
            wait(400);
            passed++;
        }

        function test_3_scrolls() {
            mouseWheel(agenda, 300, 200, 0, -480);
            save("scrolled");
            mouseWheel(agenda, 300, 200, 0, -4800);
            save("end");
            mouseWheel(agenda, 300, 200, 0, 4800);
            passed++;
        }

        function test_4_drags_the_bar() {
            const inside = item => item && (item === agenda || inside(item.parent));
            const bar = root.find(loader.item.contentItem, item => item.hideTimer !== undefined && inside(item.scrollTarget));
            const view = bar.scrollTarget;
            const x = bar.width / 2;
            tryCompare(bar, "opacity", 0);
            mouseWheel(agenda, 300, 200, 0, -120);
            tryCompare(bar, "opacity", 1);
            compare(view.contentY, 60);
            save("bar");
            tryCompare(bar, "opacity", 0);
            mousePress(bar, x, 60);
            mouseMove(bar, x, 160);
            save("bar-held");
            const room = view.contentHeight - view.height;
            fuzzyCompare(view.contentY, Math.min(room, 60 + 100 / bar.availableHeight * view.contentHeight), 1);
            mouseRelease(bar, x, 160);
            mouseClick(bar, x, bar.height - 4);
            compare(view.contentY, room);
            mouseClick(bar, x, 4);
            compare(view.contentY, 0);
            passed++;
        }

        function test_5_changes() {
            root.fill([root.event("Only one", 2, 9, 60, {})]);
            save("changed");
            root.fill([]);
            save("empty");
            passed++;
        }
    }
}
