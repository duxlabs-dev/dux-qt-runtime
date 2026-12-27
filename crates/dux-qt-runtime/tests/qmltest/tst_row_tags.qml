import QtQuick
import QtTest

TestCase {
    name: "RowTags"

    function test_tag_data() { return [{ tag: "" }, { tag: 0 }, { tag: null }, {}, { tag: false }, { tag: "z" }] }
    function test_tag(row) { console.log(row.tag) }
}
