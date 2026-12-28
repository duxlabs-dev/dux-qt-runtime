import QtQuick

Window {
    id: win
    width: 200; height: 100
    property var input: ["call a", "wait 20", "call b", "wait 20", "call c", "wait 20", "call d", "wait 20", "call e", "wait 20"]
    onVisibilityChanged: () => console.log("visibility", win.visibility)
    onVisibleChanged: () => console.log("visible", visible)
    function a() { showMaximized(); console.log("a", visible, visibility) }
    function b() { showNormal(); console.log("b", visible, visibility) }
    function c() { hide(); console.log("c", visible, visibility) }
    function d() { visibility = Window.FullScreen; console.log("d", visible, visibility) }
    function e() { visibility = Window.Hidden; console.log("e", visible, visibility) }
    Component.onCompleted: console.log(Window.AutomaticVisibility, Window.Windowed, Window.Minimized, Window.Maximized, Window.FullScreen)
}
