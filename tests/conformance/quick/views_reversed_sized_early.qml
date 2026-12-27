import QtQuick
Item {
    ListModel { id: rows }
    component L: ListView { property string n; onContentYChanged: console.log(n, "y", contentY); onCountChanged: console.log(n, "c", count, contentY); onHeightChanged: console.log(n, "h", height, contentY); onVerticalLayoutDirectionChanged: console.log(n, "dir", contentY) }
    component D: L { verticalLayoutDirection: ListView.BottomToTop }
    component H: L { height: 60 }
    component DH: D { height: 60 }
    component HD: H { verticalLayoutDirection: ListView.BottomToTop }
    component G: GridView { property string n; onContentYChanged: console.log(n, "y", contentY); onHeightChanged: console.log(n, "h", height, contentY); verticalLayoutDirection: GridView.BottomToTop }
    component X: ListView { property string n; onContentXChanged: console.log(n, "x", contentX); onWidthChanged: console.log(n, "w", contentX); layoutDirection: Qt.RightToLeft; orientation: ListView.Horizontal }
    DH { n: "dh" }
    HD { n: "hd" }
    D { n: "d"; height: 60 }
    H { n: "h"; verticalLayoutDirection: ListView.BottomToTop }
    L { n: "l1"; height: 60; verticalLayoutDirection: ListView.BottomToTop }
    L { n: "l2"; verticalLayoutDirection: ListView.BottomToTop; height: 60 }
    G { n: "g"; height: 60 }
    X { n: "x"; width: 60 }
    Component.onCompleted: Qt.quit()
}
