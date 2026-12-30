import QtQuick

// Methods of dates in functions and bindings: on copies, on variables that share a date, and on properties.
Item {
    id: root

    property date first: new Date(2026, 1, 27, 12, 30, 15, 250)
    property var kept: new Date(2026, 11, 31, 23, 59)
    property int changes: 0
    property int step: 1
    property int calls: 0
    onFirstChanged: changes++

    readonly property var days: [0, 1, 2, 3, 30, 366].map(i => at(i).getTime() - first.getTime())
    readonly property date next: at(step)
    readonly property string nextText: next.getFullYear() + "/" + next.getMonth() + "/" + next.getDate()
    readonly property bool late: at(step).getDay() === 0 || at(step).getHours() > 11

    function at(index) {
        const date = new Date(first);
        date.setDate(date.getDate() + index);
        return date;
    }

    function copied(date) {
        const copy = new Date(date);
        copy.setHours(1, 2);
        return [copy.getHours(), copy.getMinutes(), copy.getSeconds(), copy.getMilliseconds(), date.getHours()].join(":");
    }

    function shared() {
        const a = new Date(kept);
        const b = a;
        const given = b.setMonth(0, 31);
        return a.getMonth() + " " + a.getDate() + " " + (given === a.getTime()) + " " + (a === b);
    }

    function changeKept() {
        kept.setDate(kept.getDate() + 1);
        return kept.getFullYear() + " " + kept.getMonth() + " " + kept.getDate();
    }

    function every() {
        const d = new Date(first);
        const all = [];
        all.push(d.setMilliseconds(5) - first.getTime());
        all.push(d.setSeconds(70, 7) - first.getTime());
        all.push(d.setMinutes(-1, 2, 3) - first.getTime());
        all.push(d.setHours(25, 61, 61, 1001) - first.getTime());
        all.push(d.setDate(0) - first.getTime());
        all.push(d.setMonth(13, 40) - first.getTime());
        all.push(d.setFullYear(2024, 1, 29) - first.getTime());
        all.push(d.setUTCHours(3) - first.getTime());
        all.push(d.setUTCDate(31) - first.getTime());
        all.push(d.setTime(86400000.75));
        all.push(d.getUTCDate(), d.getUTCDay(), d.getUTCFullYear(), d.getUTCMonth(), d.getUTCHours());
        return all.join(" ");
    }

    function broken() {
        const d = new Date(NaN);
        const before = d.getDate();
        const same = d.setDate(3);
        const year = d.setFullYear(2020);
        return [before, same, isNaN(year), d.getFullYear(), d.getMonth()].join(" ");
    }

    function lacking() {
        const d = new Date(first);
        return [d.setDate(), d.getDate(), new Date(first).setHours(undefined), new Date(first).setHours("4") - first.getTime(),
            new Date(first).setDate(null) - first.getTime(), new Date(first).setDate(true) - first.getTime()].join(" ");
    }

    function count() {
        calls++;
        return calls;
    }

    // An effect before, between and after the calls.
    function between() {
        const d = new Date(first);
        count();
        d.setDate(count());
        d.setMonth(count());
        const text = d.getDate() + "." + d.getMonth();
        count();
        return text + " " + calls;
    }

    function own() {
        const d = new Date(first);
        Object.defineProperty(d, "getDate", { value: () => "own" });
        d.note = 4;
        d.setDate(9);
        return d.getDate() + " " + d.note + " " + new Date(d).getDate();
    }

    function wrong() {
        const o = { getDate: Date.prototype.getDate, setDate: v => "set " + v };
        let text = o.setDate(3);
        try {
            text += o.getDate();
        } catch (e) {
            text += " " + (e instanceof TypeError);
        }
        try {
            new Date(first).setNothing(1);
        } catch (e) {
            text += " " + (e instanceof TypeError);
        }
        return text;
    }

    function years() {
        const d = new Date(first);
        const before = d.getYear();
        d.setYear(99);
        return before + " " + d.getFullYear() + " " + d.getYear();
    }

    function property() {
        first.setDate(28);
        const a = first.getDate() + " " + changes;
        first.setHours(0, 0, 0, 0);
        const b = first.getHours() + " " + changes;
        const c = first;
        c.setDate(1);
        first.setYear(98);
        return [a, b, c.getDate(), first.getDate(), first.getFullYear(), changes].join(", ");
    }

    Component.onCompleted: {
        console.log(days.join(" "));
        console.log(nextText, late, next.getDate());
        console.log(copied(first), copied(kept));
        console.log(shared());
        console.log(every());
        console.log(broken());
        console.log(lacking());
        console.log(between());
        console.log(own());
        console.log(wrong());
        console.log(years());
        console.log(changeKept(), changeKept());
        step = 2;
        console.log(nextText, late);
        console.log(property());
        console.log(nextText, next.getHours());
        console.log(Date.prototype.setDate.length, Date.prototype.setHours.length, Date.prototype.setDate.name);
        first = new Date(NaN);
        console.log(nextText, late, changes);
        first.setTime(0);
        console.log(first.getTime(), changes);
        for (let i = 0; i < 3; i++)
            console.log(at(i).getTime(), copied(at(i)));
        Qt.quit();
    }
}
