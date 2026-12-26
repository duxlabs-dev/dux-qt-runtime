import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 90 90", "after 100", "move 60 90", "after 100", "move 40 90", "after 100", "move 25 90", "after 300", "release", "call report", "call h", "press 90 90", "after 100", "move 90 60", "after 100", "move 90 40", "after 100", "move 90 25", "after 300", "release", "call report", "call both", "press 90 90", "after 100", "move 60 60", "after 100", "move 40 40", "after 100", "move 25 20", "after 300", "release", "call report", "call off", "press 90 90", "after 100", "move 60 60", "after 100", "move 40 40", "release", "call report"]
    function report() { console.log(f.contentX, f.contentY) }
    function h() { f.contentX = 0; f.flickableDirection = Flickable.HorizontalFlick }
    function both() { f.flickableDirection = Flickable.HorizontalAndVerticalFlick }
    function off() { f.contentX = f.contentY = 0; f.interactive = false }
    Flickable { id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000 }
}
