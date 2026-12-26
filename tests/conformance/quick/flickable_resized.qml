import QtQuick

// The content has to fit a new size only after everyone heard of that.
Item { id: r
  function s(n, f) { console.log(n, "x", f.contentX, "item", f.contentItem.x, "w", f.width, f.contentWidth, f.height, f.contentHeight) }
  component F: Flickable { id: f; property int page: 13; property string n; contentWidth: width * 14; contentHeight: height; flickableDirection: Flickable.HorizontalFlick
    onWidthChanged: { r.s(" w" + n, f); contentX = page * width; r.s(" /w" + n, f) } onContentWidthChanged: r.s(" cw" + n, f); onContentXChanged: r.s(" cx" + n, f) }
  Item { id: p; width: 0; height: 0; F { id: a; n: "a"; anchors.fill: parent; anchors.margins: 34 } }
  Item { id: q; width: 200; height: 100; F { id: b; n: "b"; anchors.fill: parent; anchors.margins: 34 } }
  F { id: c; n: "c"; width: -68; height: 10 }
  F { id: d; n: "d"; width: 20; height: 10 }
  Component.onCompleted: { for (const f of [a,b,c,d]) s("done", f); q.width = 0; s("0", b); d.width = -5; s("-5", d); d.contentX = -100; s("-100", d); d.contentX = 100; s("100", d); d.width = -10; s("-10", d); d.contentWidth = 50; s("cw50", d);  d.contentX = 10; s("10", d); d.width = 20;  s("20", d); t.start() }
  Timer { id: t; interval: 100; onTriggered: { for (const f of [a,b,c,d]) s("later", f);  Qt.quit() } }
}
