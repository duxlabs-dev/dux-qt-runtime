import QtQuick

Item {
    id: outer

    property Component part: Component {
        Item {
            property var zeta
            property int beta: 0
            property string alpha
            property var mid
            onZetaChanged: tell("zeta")
            onBetaChanged: tell("beta")
            onAlphaChanged: tell("alpha")
            onMidChanged: tell("mid")
            function tell(what) { console.log(what, zeta, beta, alpha, mid); }
        }
    }
    Component.onCompleted: {
        const values = () => ({ zeta: 1, alpha: "a", mid: 2, beta: 3 });
        console.log("createObject");
        part.createObject(outer, values());
        console.log("incubateObject");
        part.incubateObject(outer, values(), Qt.Synchronous);
        Qt.callLater(Qt.quit);
    }
}
