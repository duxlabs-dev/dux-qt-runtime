import QtQuick
Item {
  component S: Text { width: 300; font.family: "Google Sans Flex"; wrapMode: Text.WordWrap }
  S { id: a } S { id: b; textFormat: Text.RichText } S { id: c }
  Component.onCompleted: {
    for (const px of [10, 12, 14, 16, 20, 33]) for (const lh of [0.5, 0.7, 1, 1.2, 1.4, 1.5, 2, 3]) {
      const r = [];
      for (const t of ["One", "One<br>two", "One<br>two<br>three"]) { b.font.pixelSize = px; b.lineHeight = lh; b.text = t; c.font.pixelSize = px; c.lineHeight = lh; c.text = t; c.textFormat = Text.StyledText; r.push(b.implicitHeight + "/" + b.contentHeight + "/" + c.implicitHeight) }
      console.log(px, lh, r.join("  ")) }
    b.lineHeightMode = c.lineHeightMode = Text.FixedHeight;
    for (const px of [12, 20]) for (const lh of [5, 15, 20, 30, 50]) {
      const r = [];
      for (const t of ["One", "One<br>two", "One<br>two<br>three"]) { b.font.pixelSize = px; b.lineHeight = lh; b.text = t; c.font.pixelSize = px; c.lineHeight = lh; c.text = t; r.push(b.implicitHeight + "/" + b.contentHeight + "/" + c.implicitHeight) }
      console.log("fixed", px, lh, r.join("  ")) }
    Qt.quit() }
}
