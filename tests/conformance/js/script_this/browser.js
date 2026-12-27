// The form for browsers, as moment.js has it.
(function(root, make) {
    if (typeof exports === "object" && typeof module !== "undefined")
        module.exports = make();
    else
        root.clock = make();
})(this, function() {
    function clock() { return "ticks " + clock.count++ }
    clock.count = 1;
    return clock;
});
console.log("browser", typeof this, String(this), typeof clock);
var own = 1;
function ownFunction() {}
console.log(typeof this.own, typeof this.ownFunction, typeof this.Math, typeof this.parseInt);
