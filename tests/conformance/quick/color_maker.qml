import QtQuick

Item {
    property bool done: false

    function attempt(f) {
        try {
            console.log(f());
        } catch (e) {
            console.log(e);
        }
    }

    Component.onCompleted: {
        attempt(() => Color.rgba(1, 0.5, 0, 0.5));
        attempt(() => Color.rgba(1, 0.5, 0));
        attempt(() => Color.hsla(0.5, 1, 0.5, 0.5));
        attempt(() => Color.hsva(0.5, 1, 0.5, 1));
        attempt(() => Color.fromString("steelblue"));
        attempt(() => Color.fromString("nope"));
        attempt(() => Color.equal("red", "#ff0000"));
        attempt(() => Color.equal("red", "blue"));
        attempt(() => Color.transparent("red", 0.25));
        attempt(() => Color.blend("red", "blue", 0.25));
        attempt(() => Color.blend("red", "blue", 4));
        attempt(() => Color.blend("red", "blue"));
        attempt(() => Color.darker("red", 1.5));
        attempt(() => Color.darker("red"));
        attempt(() => Color.lighter("red", 1.5));
        attempt(() => Color.tint("red", "#8000ff00"));
        attempt(() => Color.tint("red"));
        done = true;
    }
}
