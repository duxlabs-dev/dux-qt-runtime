import QtQuick

// Two fingers that push past an end: how far the content follows, which depends on how fast they are.
Window {
    id: win
    visible: true; width: 200; height: 200
    property string log
    function at() { return Math.round(f.contentY * 10) / 10 }
    property list<string> input: {
        const all = [];
        const push = (by, times) => { all.push("wheel 50 50 0 0 0 0 begin"); for (let i = 0; i < times; i++) all.push(`wheel 50 50 0 ${by * 2} 0 ${by} update`) };
        const end = () => all.push("call show", "wheel 50 50 0 0 0 0 end", "wait 600", "call rest");
        all.push("call low"); push(-60, 5); end();
        all.push("call high"); push(30, 4); for (let i = 0; i < 4; i++) all.push("wheel 50 50 0 120 0 60 momentum"); end();
        all.push("call only"); push(60, 4); end();
        all.push("call never"); push(60, 4); end();
        return all;
    }
    function show() { console.log(log); log = "" }
    function low() { f.contentY = 900; log = "" }
    function high() { f.contentY = 130; log = "" }
    function only() { f.boundsBehavior = Flickable.OvershootBounds; f.contentY = 60; log = "" }
    function never() { f.boundsBehavior = Flickable.StopAtBounds; f.contentY = 60; log = "" }
    function rest() { console.log("rests at", at()); log = "" }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000; contentY: 0
        onContentYChanged: win.log += win.at() + " "
    }
}
