import QtQuick
import QtQuick.Window
import QtQuick.Layouts
Window {
    id: w; width: 200; height: 200; visible: true
    Text { text: "t " + st.currentIndex; onTextChanged: () => console.log(text) }
    property int seen: st.currentIndex
    onSeenChanged: console.log("seen", seen)
    StackLayout { id: st; currentIndex: 1 + w.n; Item {} Item {} Item {} onCurrentIndexChanged: console.log("index", currentIndex); Component.onCompleted: console.log("done", currentIndex) }
    property int n: m + 0
    property int m: 1
    Text { text: "u " + st.currentIndex; onTextChanged: () => console.log(text) }
    Text { text: "v " + s2.currentIndex; onTextChanged: () => console.log(text) }
    StackLayout { id: s2; Item {} Item {} Item {} onCurrentIndexChanged: console.log("2 index", currentIndex); Component.onCompleted: console.log("2 done", currentIndex) }
    Timer { interval: 100; running: true; onTriggered: { console.log(w.seen); Qt.quit() } }
}
