import QtQuick
import QtTest

Item {
    id: spy
    visible: false

    property var target: null
    property string signalName: ""
    readonly property alias count: record.count
    readonly property alias valid: record.valid
    property var signalArguments: []

    TestResult { id: results }

    QtObject {
        id: record
        property int count: 0
        property bool valid: false
        property var source: null
        property int waits: 0
    }

    function clear() {
        record.count = 0;
        record.waits = 0;
        signalArguments = [];
    }

    function wait(timeout) {
        const place = results.place(), limit = timeout ?? 5000, wanted = ++record.waits;
        for (let waited = 0; waited < limit && count < wanted; waited += 50)
            results.wait(50);
        if (!results.check(count >= wanted, `'wait for signal ${signalName}' returned FALSE. ()`, place))
            results.stop();
    }

    function qtest_heard() {
        signalArguments.push(arguments);
        record.count++;
    }

    function qtest_signal(name) {
        const direct = target[name];
        if (typeof direct?.connect === "function")
            return direct;
        return /^on[A-Z]/.test(name) ? target[name[2].toLowerCase() + name.slice(3)] : undefined;
    }

    function qtest_connect() {
        record.source?.disconnect(qtest_heard);
        const source = target && signalName ? qtest_signal(signalName) : null;
        const found = typeof source?.connect === "function";
        if (target && signalName && !found)
            console.log(`Signal '${signalName}' not found`);
        record.source = found ? source : null;
        record.valid = found;
        if (!found)
            return;
        source.connect(qtest_heard);
        const watched = target;
        watched.Component.destruction.connect(() => record.valid = record.valid && spy.target !== watched);
    }

    onTargetChanged: qtest_connect()
    onSignalNameChanged: qtest_connect()
}
