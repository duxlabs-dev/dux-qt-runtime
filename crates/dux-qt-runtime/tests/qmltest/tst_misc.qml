import QtQuick
import QtTest
Item {
    id: root
    width: 200; height: 200
    Rectangle { id: r; width: 20; height: 10; color: "#336699"; Rectangle { x: 10; width: 10; height: 10; color: "#80ff0000" } }
    TestCase {
        id: tc
        name: "Misc"; when: windowShown
        function test_b_deep() { tryCompare(tc, ["a"], 1, 20) }
        function test_b_index() { tryCompare([1, 2], 1, 2, 20); tryCompare([1, 2], "length", 3, 20) }
        function test_c_args() { tryCompare(tc) }
        function test_c_args2() { tryCompare(tc, "x") }
        function test_c_args3() { tryVerify(true, 20) }
        function test_c_verify3() { verify(true, "a", "b") }
        function test_c_verifymsg() { verify(true, 3) }
        function test_c_tryverify2() { tryVerify(() => { throw new Error("inside") }, 30) }
        function test_e_render() { console.log(waitForRendering(r, 100)); r.color = "red"; console.log(waitForRendering(r, 1000)) }
        function test_f_polish() { console.log(isPolishScheduled(r), waitForItemPolished(r, 50)); console.log(waitForPolish(root, 20)) }
        function test_h_tag_data() { return [{ tag: "x y", a: 1 }, { tag: 5 }] }
        function test_h_tag(d) { console.log(d.tag, d.a) }
        function test_k_expect_tag_data() { return [{ tag: "a" }, { tag: "b" }] }
        function test_k_expect_tag(d) { expectFail("a", "only a"); compare(1, 2) }
        function test_l_expect_abort() { expectFail("", "later"); verify(false); console.log("not here") }
        function test_l_expect_none() { expectFail("", "nothing follows") }
        function test_m_skip_after() { skip("one"); console.log("not here") }
        function test_n_failtwice() { try { fail("one") } catch (e) {} fail("two") }
        function test_n_failskip() { try { fail("one") } catch (e) {} skip("two") }
        function test_o_results() { console.log(tc.qtest_results.failed, typeof qtest_results) }
        function test_p_fuzzy_types() { fuzzyCompare("a", "b", 1) }
        function test_p_fuzzy_nan() { fuzzyCompare(1, "2", 1); fuzzyCompare(1, "x", 1) }
        function test_q_msgs() { compare(1, 2, 5) }
        function test_q_msgs2() { compare({ a: [1, { b: 2 }] }, { a: [1, { b: 2 }] }); compare([undefined], [null]) }
        function test_q_same() { const o = {}; compare(o, o); compare([], []); compare({}, {}); compare("", ""); compare([], {}) }
        function test_q_date() { compare(new Date(5), new Date(5)); compare(/a/, /a/) }
        function test_q_int() { compare(1, 1.0000000001) }
        function test_q_str() { compare("1", 1) }
        function test_q_bool() { compare(true, 1) }
        function test_q_list() { compare(["a", "b"], "a,b") }
        function test_r_long() { compare("a".repeat(2000), "b") }
        function test_r_lines() { compare("a\nb", "c") }
        function test_s_warnobj() { ignoreWarning("hush"); console.warn("hush"); console.warn("hush") }
        function test_s_ignore_reference() { ignoreWarning(/ReferenceError/); Qt.callLater(() => nope()); wait(10) }
        function test_t_enum() { console.log(TestResult.RepeatUntilValidMeasurement, TestResult.RunOnce) }
        function test_data() { console.log("data") }
        function testX() { console.log("no") }
    }
}
