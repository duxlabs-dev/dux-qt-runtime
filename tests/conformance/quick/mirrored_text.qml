import QtQuick
Item {
    id: root
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    Text { id: a; width: 200; text: "hello" }
    Text { id: b; width: 200; text: "hello"; horizontalAlignment: Text.AlignLeft }
    Text { id: c; width: 200; text: "مرحبا" }
    Text { id: d; width: 200; text: "مرحبا"; horizontalAlignment: Text.AlignRight }
    TextInput { id: e; width: 200; text: "hello"; horizontalAlignment: TextInput.AlignLeft }
    TextEdit { id: f; width: 200; text: "hello"; horizontalAlignment: TextEdit.AlignRight }
    function read() {
        console.log([a,b,c,d,e,f].map(x => x.horizontalAlignment + "/" + x.effectiveHorizontalAlignment).join(" "))
    }
    Component.onCompleted: {
        read()
        LayoutMirroring.enabled = false
        read()
        LayoutMirroring.enabled = true
        b.horizontalAlignment = Text.AlignRight
        e.horizontalAlignment = TextInput.AlignHCenter
        read()
        b.horizontalAlignment = undefined
        read()
        Qt.quit()
    }
}
