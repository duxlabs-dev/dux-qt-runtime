// What names give in a function that outlives the component instance it was made in.
import QtQuick
import "after_the_end"
import "after_the_end" as Es
import "after_the_end/code.js" as Lib
Item { id: root; width: 10
  property string own: "own"
  property var kept
  Component { id: c; Item { id: it; property string mine: "mine"
    function method() { return "m" }
    Component.onDestruction: {
      const tell = (n, f) => { let r; try { r = String(f()) } catch (e) { r = "! " + e } console.log(n, r) };
      const all = () => { tell("Store", () => Store.n); tell("Store.keep", () => { Store.keep = !Store.keep; return Store.keep }); tell("enum", () => Plain.C); tell("Item", () => Item.Center); tell("Es", () => Es.Store.n); tell("Es.Plain", () => Es.Plain.B);
        tell("Lib", () => Lib.f() + Lib.v); tell("Qt", () => Qt.rgba(1, 0, 0, 1)); tell("console", () => typeof console); tell("root", () => root); tell("root.own", () => root.own); tell("own", () => own); tell("it", () => it); tell("mine", () => mine); tell("method", () => method()); tell("width", () => width); tell("typeof mine", () => typeof mine); tell("typeof own", () => typeof own); tell("typeof Store", () => typeof Store); tell("nothing", () => nothing); tell("set own", () => { own = "x" }); tell("set mine", () => { mine = "x" }); tell("this", () => typeof this); tell("Text", () => Text.AlignRight); tell("new", () => c); };
       root.kept = all;
    } } }
  Loader { id: l; sourceComponent: c }
  Timer { interval: 10; running: true; onTriggered: l.sourceComponent = null }
  Timer { interval: 60; running: true; onTriggered: { root.kept(); console.log("done", root.own); Qt.quit() } }
}
