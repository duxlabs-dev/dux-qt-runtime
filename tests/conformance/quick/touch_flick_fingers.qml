import QtQuick

Window {
    visible: true
    width: 400
    height: 200
    property var input: ["touch press 0 40 180 press 1 100 180", "wait 20", ...slide(15), "touch release 0 40 30 release 1 100 30", "wait 600", "call told"]
    function slide(n) {
        let all = [];
        for (let i = 1; i <= n; i++)
            all.push(`touch move 0 40 ${180 - i * 10} move 1 100 ${180 - i * 10}`, "wait 20");
        return all;
    }
    function told() { console.log("went", Math.round(list.contentY / 40) * 40); list.contentY = 0; }
    ListView {
        id: list
        width: 200
        height: 200
        model: 200
        flickDeceleration: 20000
        onMovementStarted: console.log("moves")
        onMovementEnded: console.log("rests")
        delegate: Item {
            width: 200
            height: 40
            required property int index
            Text { text: index }
            MouseArea { anchors.fill: parent; onPressed: console.log("pressed", index); onCanceled: console.log("canceled", index); onClicked: console.log("clicked", index) }
        }
    }
}
