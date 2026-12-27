import QtQuick
import "script_this/user.js" as User
import "script_this/library.js" as Library
import "script_this/module.mjs" as Module

// What a script puts on its `this` is a name for all, as moment.js and others in the form for browsers count on.
Item {
    id: root
    property string bound: typeof clock === "function" ? clock() : "none"
    Component.onCompleted: {
        console.log(bound, User.available(), User.tick(), User.zone(), User.members());
        console.log(typeof clock, clock(), clock.zone("a"), ofLibrary, typeof nothing);
        console.log(Library.kept, Library.seen(), Library.ofLibrary, Module.seen());
        console.log(changes, User.change(), changes);
        try { Library.change(); console.log("written", changes) } catch (e) { console.log(e) }
        try { changes = 7; console.log("written", changes) } catch (e) { console.log(e) }
        console.log(this === root, typeof hasOwnProperty, typeof valueOf);
        Qt.quit();
    }
}
