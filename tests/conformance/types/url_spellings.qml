import QtQuick

Item {
    property url u: "file:///a/b c.png"
    onUChanged: console.log("changed", u)
    Component.onCompleted: {
        for (const next of ["file:///a/b%20c.png", "file:///a/b c.png", "FILE:///a/b c.png", "file:///a/%62 c.png", "file:///a/b/../b c.png", "file:///a/b%2Fc.png",
                "file:///a/b/c.png", "http://Host.org/x", "http://host.org/x", "http://host.org/x/", "http://host.org/%41", "http://host.org/A", "http://host.org/%7e", "http://host.org/~",
                "http://host.org/%c3%a9", "http://host.org/\u00e9", "http://host.org/%C3%A9", "http://host.org/?a=%26", "http://host.org/?a=&", "http://host.org/%", "http://host.org/%25", "", "x\\y", "x%5Cy"]) {
            console.log("--", next);
            u = next;
        }
        Qt.quit()
    }
}
