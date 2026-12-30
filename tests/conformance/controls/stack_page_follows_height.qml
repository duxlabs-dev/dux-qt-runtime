import QtQuick
import QtQuick.Controls.Basic

// A page that the stack made has the stack's size for as long as it is there.
Item {
    id: root

    width: 300
    height: 300

    function show(what) {
        const page = stack.currentItem;
        console.log(what, page.width, page.height);
    }

    StackView {
        id: stack

        width: 200
        height: 100
    }

    Component {
        id: page

        Rectangle {
            implicitWidth: 30
            implicitHeight: 40
        }
    }

    Component.onCompleted: {
        stack.push(page, StackView.Immediate);
        show("pushed");
        stack.height = 150;
        show("taller");
        stack.width = 250;
        show("wider");
        stack.replace(page, StackView.Immediate);
        show("replaced");
        stack.height = 180;
        show("taller");
        Qt.quit();
    }
}
