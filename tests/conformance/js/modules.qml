// JavaScript modules: live exports, one instance for all, cycles, and what goes wrong.
import QtQuick
import QtQml.WorkerScript
import "modules/lib.mjs" as Lib
import "modules/lib.mjs" as Again
import "modules/sub/more.mjs" as More
import "modules/cycle.mjs" as Cycle
import "modules/forms.mjs" as Forms
import "modules/anonymous.mjs" as Anonymous
Item {
    id: root
    property int bound: Lib.hits
    property string n: Lib.name
    property var f: Lib.halved
    function t(name, g) { try { console.log(name, g()) } catch (e) { console.log(name, "threw", e.name, e.message) } }
    WorkerScript { id: worker; source: "modules/work.mjs"; onMessage: m => { console.log("worker", m); Qt.quit() } }
    function load(script) {
        try {
            Qt.createQmlObject('import QtQuick; import "modules/' + script + '" as S; Item { property var a: S.a }', root);
            console.log("loaded", script);
        } catch (e) {
            console.log(e.qmlErrors.map(e => String(e.fileName).split("/").pop() + ":" + e.lineNumber + ":" + e.columnNumber + ": " + e.message.replace(/file:.*\//, "")).join(" / "));
        }
    }
    Component.onCompleted: {
        t("bound", () => bound + " " + n);
        t("hit", () => Lib.hit() + " " + Lib.hits + " " + bound + " " + Again.hits + " " + Lib.count() + " " + More.counter);
        t("half", () => Lib.halved(5) + " " + f(7) + " " + Lib.other(3));
        t("keys", () => Lib.keys() + " / " + Object.keys(Lib).join());
        t("box", () => new Lib.Box(4).twice);
        t("default", () => Lib.default());
        t("globals", () => Lib.globals());
        t("strict", () => Lib.strict());
        t("root", () => Lib.rootSeen());
        t("missing", () => Lib.nothing + " " + typeof Lib.nothing);
        t("nested", () => { Lib.obj.a = 9; return Again.obj.a + " " + Lib.obj.list.length });
        t("same", () => typeof Lib + " " + (Lib === Again));
        t("in", () => ("name" in Lib) + " " + ("x" in Lib));
        t("cycle", () => Cycle.a() + " " + Cycle.x);
        t("forms", () => Object.keys(Forms).join());
        t("values", () => [Forms.p, Forms.r, Forms.s, Forms.one, Forms.two, Forms.pl, Forms.halve(8), Forms.late].join());
        t("renamed", () => { const before = Forms.renamed; Forms.setLocal("set"); return before + " " + Forms.renamed });
        t("short", () => JSON.stringify(Forms.short()));
        t("shadow", () => Forms.shadow("x"));
        t("call", () => Forms.callHalf());
        t("class", () => new Forms.default().name());
        t("where", () => { try { Forms.where() } catch (e) { return e.lineNumber } });
        t("names", () => Anonymous.default.name + " " + Anonymous.default() + " " + Anonymous.f.name);
        ["syntax.mjs", "nofile.mjs", "await.mjs", "bad.js", "nope.js", "imp.js"].forEach(load);
        worker.sendMessage({ n: 5 });
    }
}
