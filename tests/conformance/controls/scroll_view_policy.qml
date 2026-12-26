import QtQuick
import QtQuick.Controls.Basic

// The attached property sets up the bar that the style gives the view.
Item {
    width: 200
    height: 200

    ScrollView {
        id: off
        width: 100
        height: 50
        contentWidth: 200
        contentHeight: 200
        ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
        ScrollBar.vertical.policy: ScrollBar.AlwaysOff

        Rectangle { width: 200; height: 200 }
    }
    ScrollView {
        id: mixed
        y: 60
        width: 100
        height: 50
        contentHeight: 200
        ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
        ScrollBar.vertical: ScrollBar {
            id: own
            policy: ScrollBar.AlwaysOn
        }

        Rectangle { width: 200; height: 200 }
    }
    ScrollView {
        id: on
        y: 120
        width: 100
        height: 50
        contentWidth: 200
        contentHeight: 200
        ScrollBar.vertical.policy: ScrollBar.AlwaysOn
        ScrollBar.vertical.interactive: false

        Rectangle { width: 200; height: 200 }
    }

    function tell(v) {
        for (const b of [v.ScrollBar.horizontal, v.ScrollBar.vertical])
            console.log(b.policy, b.interactive, b.visible, b.x, b.y, b.width, b.height, b.size, b.position);
        console.log(v.effectiveScrollBarWidth, v.effectiveScrollBarHeight, v.availableWidth);
    }

    Timer {
        interval: 50
        running: true
        onTriggered: {
            tell(off);
            tell(mixed);
            tell(on);
            console.log(mixed.ScrollBar.vertical === own);
            Qt.quit();
        }
    }
}
