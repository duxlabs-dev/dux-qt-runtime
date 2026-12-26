import QtQuick

// The implicit width of a text that is elided, and of one that is as wide as that.
Item { id: r
  component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 20; text: "Default"; width: 60 }
  T { id: a; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1 }
  T { id: b; elide: Text.ElideRight; maximumLineCount: 1 }
  T { id: c; elide: Text.ElideRight; wrapMode: Text.WordWrap }
  T { id: d; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1; text: "Default profile" }
  T { id: e; elide: Text.ElideRight; wrapMode: Text.Wrap; maximumLineCount: 1; text: "Default" }
  T { id: f; elide: Text.ElideNone; wrapMode: Text.WordWrap; maximumLineCount: 1; text: "Default profile" }
  T { id: g; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1; width: Math.min(implicitWidth, 60) }
  T { id: h; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1; width: Math.min(implicitWidth, 66) }
  T { id: i; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 2; text: "Default profile name" }
  T { id: j; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1; width: 67.05 }
  T { id: k; elide: Text.ElideRight; wrapMode: Text.WordWrap; maximumLineCount: 1; width: 0 }
  Component.onCompleted: { [a,b,c,d,e,f,g,h,i,j,k].forEach((o, n) => console.log("abcdefghijkl"[n], o.width, o.implicitWidth, o.contentWidth, o.lineCount, o.truncated)); Qt.quit() }
}
