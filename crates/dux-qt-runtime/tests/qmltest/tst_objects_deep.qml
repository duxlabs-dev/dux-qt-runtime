import QtQuick
import QtTest

Item {
    id: root
    width: 20
    height: 20

    Component { id: nested; Item {} }

    TestCase {
        name: "ObjectsDeep"
        when: windowShown

        function test_missing_child() {
            let innermost = root;
            for (let depth = 0; depth < 40; depth++)
                innermost = nested.createObject(innermost, { objectName: "level " + depth });
            compare(findChild(root, "missing"), null);
            compare(findChild(root, "level 39"), innermost);
        }

        function test_save_fails() {
            const image = grabImage(root);
            for (const name of ["/nowhere/a.png", "/tmp/a.unknown"]) {
                try {
                    image.save(name);
                    console.log("saved");
                } catch (e) {
                    console.log(e.message.startsWith(`Can't save to ${name}: `));
                }
            }
        }
    }
}
