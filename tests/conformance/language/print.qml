import QtQml

QtObject {
    Component.onCompleted: {
        console.log(typeof print);
        print("a", { x: 1 }, [1], 2);
        Qt.quit();
    }
}
