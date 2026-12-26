import QtQuick

Item {
    id: top
    property var source: null
    Component { id: list; QtObject { property int count: 3 } }
    component Reader: Item {
        property string name
        property var model
        readonly property string text: "count " + model?.count
        onModelChanged: console.log(name, "model", model ? "there" : model)
        onTextChanged: console.log(name, text)
    }
    component Typed: Item {
        property string name
        property QtObject model
        readonly property string text: "count " + model?.count
        onModelChanged: console.log(name, "model", model ? "there" : model)
        onTextChanged: console.log(name, text)
    }
    Component { id: reader; Reader {} }
    Component { id: typed; Typed {} }
    Reader { id: assigned; name: "assigned" }
    Reader { id: bound; name: "bound"; model: top.source }
    Reader { id: computed; name: "computed"; Component.onCompleted: model = Qt.binding(() => top.source) }
    Typed { id: typedAssigned; name: "typed" }
    property var readers: []
    property var models: []
    Component.onCompleted: {
        const made = () => { const m = list.createObject(top); models.push(m); return m; };
        const initial = reader.createObject(top, { name: "initial", model: made() });
        assigned.model = made();
        top.source = made();
        typedAssigned.model = made();
        const typedInitial = typed.createObject(top, { name: "typedInitial", model: made() });
        readers = [initial, assigned, bound, computed, typedAssigned, typedInitial];
        console.log("-- destroy");
        for (const m of models) m.destroy();
        after.start();
    }
    Timer {
        id: after
        interval: 100
        onTriggered: {
            console.log("-- after");
            // The first still holds what is left of its object, which only a script can tell from null.
            console.log(top.readers[0].text);
            for (const r of top.readers.slice(1)) {
                let read;
                try { read = r.model.count; } catch (e) { read = String(e); }
                console.log(r.name, r.text, typeof r.model, r.model === null, !r.model, r.model == null, read);
            }
            Qt.quit();
        }
    }
}
