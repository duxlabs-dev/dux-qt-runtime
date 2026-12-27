import QtQuick
import QtTest

Item {
    id: testCase
    visible: false

    property string name
    property bool when: true
    property bool completed: false
    property bool running: false
    property bool optional: false
    readonly property bool windowShown: qtest_results.windowShown
    readonly property TestResult qtest_results: TestResult {}
    readonly property TestEvent qtest_events: TestEvent {}
    property var qtest_temporaryObjects: []

    function initTestCase() {}
    function cleanupTestCase() {}
    function init() {}
    function cleanup() {}

    // What a test asserts

    function fail(msg) {
        qtest_results.fail(msg === undefined ? "" : String(msg), qtest_results.place());
        qtest_results.stop();
    }

    function verify(cond, msg) {
        const place = qtest_results.place();
        if (arguments.length > 2)
            qtest_misuse("More than two arguments given to verify(). Did you mean tryVerify() or tryCompare()?", place);
        qtest_verify(cond, msg, "verify()", place);
    }

    function compare(actual, expected, msg) {
        qtest_compare(actual, expected, msg ?? "Compared values are not the same", qtest_results.place());
    }

    function fuzzyCompare(actual, expected, delta, msg) {
        const same = qtest_near(actual, expected, delta);
        const text = msg ?? `Compared values are not the same with delta(${delta})`;
        qtest_check(same, String(text), qtest_results.place(), actual, expected);
    }

    function tryVerify(expressionFunction, timeout, msg) {
        const place = qtest_results.place();
        if (!(expressionFunction instanceof Function))
            qtest_misuse("First argument must be a function", place);
        if (timeout !== undefined && typeof timeout !== "number")
            qtest_misuse("timeout should be a number", place);
        qtest_waitUntil(expressionFunction, timeout);
        qtest_verify(expressionFunction(), msg, "function returned false", place);
    }

    function tryCompare(obj, prop, value, timeout, msg) {
        const place = qtest_results.place();
        if (arguments.length < 2 || typeof prop !== "string" && typeof prop !== "number")
            qtest_misuse("A property name as string or index is required for tryCompare", place);
        if (arguments.length < 3)
            qtest_misuse("A value is required for tryCompare", place);
        if (timeout !== undefined && typeof timeout !== "number")
            qtest_misuse("timeout should be a number", place);
        qtest_waitUntil(() => qtest_same(obj[prop], value), timeout);
        qtest_compare(obj[prop], value, msg ?? "property " + prop, place);
    }

    function skip(msg) {
        qtest_results.skip(msg === undefined ? "" : String(msg), qtest_results.place());
        qtest_results.stop();
    }

    function expectFail(tag, msg) {
        qtest_expect("expectFail", tag, msg, false, qtest_results.place());
    }

    function expectFailContinue(tag, msg) {
        qtest_expect("expectFailContinue", tag, msg, true, qtest_results.place());
    }

    function warn(msg) {
        qtest_results.warn(msg === undefined ? "" : String(msg), qtest_results.place());
    }

    function ignoreWarning(msg) {
        qtest_results.ignore(msg ?? "");
    }

    function failOnWarning(msg) {
        qtest_results.forbid(msg ?? "");
    }

    // Time

    function wait(ms) {
        qtest_results.wait(ms ?? 0);
    }

    function sleep(ms) {
        qtest_results.sleep(ms ?? 0);
    }

    function waitForRendering(item, timeout) {
        if (!item)
            qtest_misuse("No item given to waitForRendering", qtest_results.place());
        return qtest_results.waitForFrame(item, timeout ?? 5000);
    }

    function isPolishScheduled(itemOrWindow) {
        if (!itemOrWindow)
            qtest_misuse("isPolishScheduled requires an Item or Window type", qtest_results.place());
        return qtest_results.isPolishScheduled(itemOrWindow);
    }

    function waitForItemPolished(item, timeout) {
        return waitForPolish(item, timeout);
    }

    function waitForPolish(windowOrItem, timeout) {
        if (!windowOrItem)
            qtest_misuse("waitForPolish requires an Item or Window type", qtest_results.place());
        qtest_waitUntil(() => !qtest_results.isPolishScheduled(windowOrItem), timeout);
        return !qtest_results.isPolishScheduled(windowOrItem);
    }

    // Objects

    function createTemporaryQmlObject(qml, parent, filePath) {
        const object = Qt.createQmlObject(qml, parent, filePath ?? "inline");
        qtest_temporaryObjects.push(object);
        return object;
    }

    function createTemporaryObject(component, parent, properties) {
        const object = component.createObject(parent, properties ?? {});
        if (object)
            qtest_temporaryObjects.push(object);
        return object;
    }

    function findChild(parent, objectName) {
        return qtest_results.findChild(parent, objectName);
    }

    function grabImage(item) {
        return qtest_results.grab(item);
    }

    // Input

    function mousePress(item, x, y, button, modifiers, delay) {
        qtest_events.mousePress(item, x, y, button, modifiers, delay);
    }

    function mouseRelease(item, x, y, button, modifiers, delay) {
        qtest_events.mouseRelease(item, x, y, button, modifiers, delay);
    }

    function mouseClick(item, x, y, button, modifiers, delay) {
        qtest_events.mouseClick(item, x, y, button, modifiers, delay);
    }

    function mouseDoubleClickSequence(item, x, y, button, modifiers, delay) {
        qtest_events.mouseDoubleClickSequence(item, x, y, button, modifiers, delay);
    }

    function mouseMove(item, x, y, delay, buttons, modifiers) {
        qtest_events.mouseMove(item, x, y, delay, buttons, modifiers);
    }

    function mouseWheel(item, x, y, xDelta, yDelta, buttons, modifiers, delay) {
        qtest_events.mouseWheel(item, x, y, buttons, modifiers, xDelta, yDelta, delay);
    }

    function mouseDrag(item, x, y, dx, dy, button, modifiers, delay) {
        const fromX = x ?? item.width / 2, fromY = y ?? item.height / 2;
        const past = TestUtil.dragThreshold + 1, held = button ?? Qt.LeftButton;
        const third = d => Math.abs(Math.round(d / 3)) < past ? 0 : Math.round(d / 3);
        const steps = [[dx > 0 ? past : 0, dy > 0 ? past : 0]];
        if (third(dx) || third(dy))
            steps.push([third(dx), third(dy)], [2 * third(dx), 2 * third(dy)]);
        steps.push([dx, dy]);
        mousePress(item, fromX, fromY, held, modifiers, delay);
        for (const [stepX, stepY] of steps)
            mouseMove(item, fromX + stepX, fromY + stepY, delay, held, modifiers);
        mouseRelease(item, fromX + dx, fromY + dy, held, modifiers, delay);
    }

    function touchEvent(item) {
        const events = qtest_events;
        return {
            press: function (id, target, x, y) {
                events.touch("press", id, target ?? item, x, y);
                return this;
            },
            move: function (id, target, x, y) {
                events.touch("move", id, target ?? item, x, y);
                return this;
            },
            stationary: function (id) {
                events.touch("stationary", id);
                return this;
            },
            release: function (id, target, x, y) {
                events.touch("release", id, target ?? item, x, y);
                return this;
            },
            commit: function () {
                events.commitTouch(item);
                return this;
            }
        };
    }

    function keyPress(key, modifiers, delay) {
        qtest_events.keyPress(key, modifiers, delay);
    }

    function keyRelease(key, modifiers, delay) {
        qtest_events.keyRelease(key, modifiers, delay);
    }

    function keyClick(key, modifiers, delay) {
        qtest_events.keyPress(key, modifiers, delay);
        qtest_events.keyRelease(key, modifiers, delay);
    }

    function keySequence(keySequence) {
        for (const [key, modifiers] of qtest_events.strokes(keySequence))
            keyClick(key, modifiers);
    }

    // Values

    function qtest_compareInternal(act, exp) {
        return qtest_same(act, exp);
    }

    function qtest_same(a, b) {
        if (a === b)
            return true;
        if (a === null || b === null || a === undefined || b === undefined)
            return false;
        const kind = qtest_results.kind(a), other = qtest_results.kind(b);
        if (kind !== other)
            return [kind, other].includes("string") && [kind, other].some(k => k === "color" || k === "url")
                && String(a) === String(b);
        switch (kind) {
        case "number":
            return Math.abs(a - b) <= 1e-5 || isNaN(a) && isNaN(b);
        case "array":
            return a.length === b.length && Array.from(a).every((v, i) => qtest_same(v, b[i]));
        case "date":
            return a.getTime() === b.getTime();
        case "regexp":
            return String(a) === String(b);
        case "object":
            return Object.keys(a).length === Object.keys(b).length
                && Object.keys(a).every(k => k in b && qtest_same(a[k], b[k]));
        case "vector3d":
        case "value":
            return qtest_results.sameValue(a, b);
        default:
            return false;
        }
    }

    function qtest_near(a, b, delta) {
        if (qtest_results.kind(a) === "color" || qtest_results.kind(b) === "color")
            return qtest_results.nearColor(a, b, delta);
        return Math.abs(a - b) <= delta;
    }

    function qtest_show(v) {
        if (typeof v === "function")
            return "function() { [native code] }";
        if (Array.isArray(v))
            return `[${v}]`;
        if (v instanceof Date && !isNaN(v)) {
            const local = new Date(v.getTime() - v.getTimezoneOffset() * 60000);
            return local.toISOString().slice(0, -1);
        }
        switch (qtest_results.kind(v)) {
        case "url":
            return `Qt.url(${v})`;
        case "vector3d":
            return `Qt.vector3d(${v.x}, ${v.y}, ${v.z})`;
        default:
            return String(v);
        }
    }

    function qtest_check(ok, text, place, actual, expected) {
        if (!qtest_results.check(ok, text, place, qtest_show(actual), qtest_show(expected)))
            qtest_results.stop();
    }

    function qtest_compare(actual, expected, msg, place) {
        qtest_check(qtest_same(actual, expected), String(msg), place, actual, expected);
    }

    function qtest_verify(cond, msg, otherwise, place) {
        const text = cond ? `'${msg ?? ""}' returned TRUE unexpectedly. ()` : `'${msg ?? otherwise}' returned FALSE. ()`;
        if (!qtest_results.check(!!cond, text, place))
            qtest_results.stop();
    }

    function qtest_misuse(text, place) {
        qtest_results.fail(text, place);
        qtest_results.stop();
    }

    function qtest_expect(what, tag, msg, goesOn, place) {
        if (tag === undefined)
            qtest_results.warn(`tag argument missing from ${what}()`, place);
        if (msg === undefined)
            qtest_results.warn(`message argument missing from ${what}()`, place);
        qtest_results.expect(tag ?? "", msg ?? "", goesOn, place);
    }

    function qtest_waitUntil(holds, timeout) {
        const limit = timeout ?? 5000;
        if (!holds())
            qtest_results.wait(0);
        for (let waited = 0; waited < limit && !holds(); waited += 50)
            qtest_results.wait(50);
    }

    // The run

    function qtest_attempt(name, row) {
        try {
            return testCase[name](row);
        } catch (e) {
            qtest_results.caught(e);
        }
    }

    function qtest_tidy() {
        qtest_results.wait(0);
        for (const object of qtest_temporaryObjects.splice(0))
            qtest_results.destroy(object);
    }

    function qtest_runOnce(name, row) {
        qtest_attempt("init");
        if (qtest_results.skipped)
            return qtest_tidy();
        qtest_attempt(name, row);
        qtest_results.called();
        qtest_attempt("cleanup");
        qtest_tidy();
    }

    function qtest_benchmark(name, row) {
        qtest_attempt("init");
        if (qtest_results.skipped)
            return qtest_tidy();
        const once = name.startsWith("benchmark_once_"), started = Date.now();
        let times = 0;
        do {
            qtest_attempt(name, row);
            times++;
        } while (!once && !qtest_results.failed && !qtest_results.skipped && Date.now() - started < 50);
        const total = Date.now() - started;
        qtest_attempt("cleanup");
        qtest_tidy();
        qtest_results.measured(total, times);
    }

    function qtest_rows(name) {
        const own = name + "_data", isOwn = typeof testCase[own] === "function", given = isOwn ? own : "init_data";
        if (typeof testCase[given] !== "function")
            return [null];
        const rows = qtest_attempt(given);
        if (qtest_results.failed || !isOwn && qtest_results.skipped)
            return [];
        if (rows?.length)
            return rows;
        if (!isOwn)
            return [null];
        qtest_results.warn(`no data supplied for ${name}() by ${given}()`, qtest_results.place());
        return [];
    }

    function qtest_runFunction(name) {
        qtest_results.enter(testCase.name, name, "");
        const rows = qtest_rows(name);
        if (rows.length === 0)
            return qtest_results.abandon();
        rows.forEach((row, index) => {
            if (row != null)
                row.tag ||= "row " + index;
            const tag = String(row?.tag ?? "");
            if (!qtest_results.isWanted(testCase.name, name, tag))
                return;
            qtest_results.enter(testCase.name, name, tag);
            name.startsWith("benchmark_") ? qtest_benchmark(name, row) : qtest_runOnce(name, row);
            qtest_results.leave();
        });
    }

    function qtest_fixture(name) {
        qtest_results.enter(testCase.name, name, "");
        qtest_attempt(name);
        qtest_tidy();
        return qtest_results.leave();
    }

    function qtest_run() {
        const isTest = k => /^(test|benchmark)_/.test(k) && !k.endsWith("_data") && typeof testCase[k] === "function";
        const names = [];
        for (const k in testCase)
            if (isTest(k) && qtest_results.isWanted(testCase.name, k, null))
                names.push(k);
        if (names.length && !qtest_results.listed(testCase.name, names.sort())) {
            running = true;
            if (qtest_fixture("initTestCase"))
                names.forEach(k => qtest_runFunction(k));
            qtest_fixture("cleanupTestCase");
            running = false;
        }
        completed = true;
        qtest_results.finished();
    }

    onWhenChanged: qtest_results.offer(testCase)
    Component.onCompleted: qtest_results.join(testCase)
}
