import QtQuick

// A document tells its first mistake, or the way to that of a type it uses, each time it is loaded.
Item {
    Component.onCompleted: {
        const names = [
            "Low", "Low", "Root", "PropType", "PropList", "PropAndType", "InComp", "Inline", "InlineProp", "UseInline",
            "UseInline2", "InlineCycle", "UseSing", "UseUse", "Js", "UseJs", "SelfRef", "Twice", "Syn", "PropSyn",
            "PropSyn2", "Missing",
        ];
        for (const name of names) {
            const c = Qt.createComponent("faults/" + name + ".qml");
            console.log("##", name, c.status === Component.Ready);
            console.log(c.errorString().replace(/file:.*\/faults\//g, ""));
        }
        loader.source = "faults/UseUse.qml";
        console.log(loader.status === Loader.Error);
        Qt.quit();
    }

    Loader {
        id: loader
    }
}
