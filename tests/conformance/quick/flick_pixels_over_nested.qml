import QtQuick

// A list in another one that two fingers push past its end: which of them follows.
Window {
    id: win
    visible: true; width: 200; height: 200
    function at(f) { return Math.round(f.contentY * 10) / 10 }
    function show(what) { console.log(what, "inner", at(inner), "outer", at(outer)) }
    property list<string> input: {
        const all = [];
        const push = (by, times) => { all.push("wheel 50 50 0 0 0 0 begin"); for (let i = 0; i < times; i++) all.push(`wheel 50 50 0 ${by * 2} 0 ${by} update`, "call now"); all.push("wheel 50 50 0 0 0 0 end", "wait 600", "call rest") };
        push(-60, 7); push(60, 9); all.push("call stop"); push(-60, 9);
        return all;
    }
    function now() { show("now") }
    function rest() { show("rests") }
    function stop() { inner.boundsBehavior = Flickable.StopAtBounds; inner.contentY = 100; outer.contentY = 0; show("stops") }
    Flickable {
        id: outer; width: 150; height: 150; contentWidth: 150; contentHeight: 1000
        Flickable { id: inner; width: 100; height: 100; contentWidth: 100; contentHeight: 300 }
    }
}
