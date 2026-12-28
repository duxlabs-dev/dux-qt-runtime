import QtQuick

// Formatted texts in several scripts.
Flickable {
    contentHeight: words.height
    clip: true
    Text {
        id: words
        width: parent.width
        color: Colors.ink
        linkColor: Colors.accent
        wrapMode: Text.Wrap
        textFormat: Text.RichText
        text: "<h3>Details</h3><p>Some <b>bold</b> and <i>slanted</i> words, a <a href='https://example.org'>link</a> and<br>a second line.</p><ul><li>One</li><li>Two</li></ul>"
        onLinkActivated: link => Qt.openUrlExternally(link)
    }
    Text { y: words.height + 20; width: parent.width; color: Colors.ink; wrapMode: Text.WordWrap; maximumLineCount: 6; elide: Text.ElideRight; textFormat: Text.MarkdownText; text: "# Title\nA *few* words with `code`, שלום, 日本語 and 🎉.\n\n- first\n- second" }
}
