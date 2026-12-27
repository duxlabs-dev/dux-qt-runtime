import QtQuick
import QtTest

TestCase {
    id: tc
    name: "Messages"
    function test_r_throw() { nothing.x = 1 }
    function test_r_throw2() { throw new Error("mine") }
    function test_s_fuzzy() { fuzzyCompare(1, 1.1, 0.2); fuzzyCompare(1, 2, 0.5) }
    function test_s_fuzzy_msg() { fuzzyCompare(1, 2, 0.5, "far") }
    function test_s_fuzzy_color() { fuzzyCompare("#ff0000", "#fe0000", 2); fuzzyCompare("red", "blue", 2) }
    function test_t_expect() { expectFail("", "known"); compare(1, 2); compare(3, 4) }
    function test_t_expect_continue() { expectFailContinue("", "known"); compare(1, 2); compare(3, 3) }
    function test_t_expect_pass() { expectFail("", "known"); compare(1, 1) }
    function test_u_warn() { warn("careful"); console.log("log"); console.warn("warned"); console.error("err"); console.info("info"); console.debug("dbg") }
    function test_v_ignore() { ignoreWarning("hush"); console.warn("hush") }
    function test_v_ignore_re() { ignoreWarning(/hu.*/); console.warn("hush") }
    function test_v_ignore_unseen() { ignoreWarning("never") }
    function test_v_failon() { failOnWarning(/bad/); console.warn("bad thing") }
    function test_w_try() { tryCompare(tc, "width", 5, 60) }
    function test_w_try_msg() { tryCompare(tc, "width", 5, 60, "wide") }
    function test_w_tryverify() { tryVerify(() => false, 60) }
    function test_w_tryverify_msg() { tryVerify(() => false, 60, "never so") }
    function test_x_func() { compare(function() {}, 1) }
    function test_x_regex() { compare(/a/, /b/) }
    function test_y_undefined_msg() { compare(undefined, 1, undefined) }
    function test_z_nested() { helper() }
    function helper() { compare("deep", "deeper") }
}
