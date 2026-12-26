import QtQuick

// A text of one line in all is elided whether it may wrap or not.
Item { id: r
  component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 20; text: "Default"; width: 60; elide: Text.ElideRight; wrapMode: Text.WordWrap }
  T { } T { text: "Default profile" } T { text: "My Default" } T { text: "Default\nprofile" } T { text: "My\nDefault" } T { text: "My\nDefault"; height: 30 } T { text: "My\nDefault"; height: 60 }  T { text: "Default is"; height: 60 } T { text: "My Default it is"; height: 60 }
  T { wrapMode: Text.WrapAnywhere } T { wrapMode: Text.Wrap } T { text: "Default is"; maximumLineCount: 3 } T { text: "My Default is"; maximumLineCount: 3 } T { text: "My Default"; maximumLineCount: 3 } T { text: "My Default"; maximumLineCount: 2 }
  T { textFormat: Text.StyledText } T { textFormat: Text.StyledText; text: "<b>Default</b> is" } T { elide: Text.ElideMiddle } T { elide: Text.ElideLeft; text: "My Default" } T { elide: Text.ElideMiddle; text: "My Default" } T { height: 60 } T { height: 10 } T { maximumLineCount: 2 } T { width: 0 } T { width: 67.5 } T { width: 67.6 } T { text: "A\nDefault"; wrapMode: Text.NoWrap }
  Component.onCompleted: { Array.from(r.children).forEach((o, n) => console.log(n, JSON.stringify(o.text), o.width, o.height, "|", o.implicitWidth, o.implicitHeight, "|", o.contentWidth, o.contentHeight, o.lineCount, o.truncated));   Qt.quit() }
}
