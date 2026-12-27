.import "browser.js" as Browser
.import "plugin.js" as Plugin
function available() { return typeof clock !== "undefined" }
function tick() { return clock() }
function zone() { return clock.zone("z") }
function change() { try { return ++changes } catch (e) { return String(e) } }
function members() { return Object.keys(Browser).join() }
