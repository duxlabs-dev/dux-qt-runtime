import { half, counter as n, bump } from "./sub/more.mjs"
import * as all from "./sub/more.mjs"
import dflt, { late } from "./sub/more.mjs"
export let hits = 0;
export const name = "lib";
export function hit() { hits++; bump(); return hits; }
export function halved(x) { return half(x); }
export function count() { return n; }
export function keys() { return Object.keys(all).join(); }
export class Box { constructor(v) { this.v = v } get twice() { return this.v * 2 } }
export { half as other } from "./sub/more.mjs"
export default function () { return "default " + dflt }
export function globals() { return [typeof Qt, typeof console, typeof this, typeof qsTr, typeof print, typeof XMLHttpRequest].join() }
export function strict() { try { undeclared = 1; return "sloppy" } catch (e) { return e.name } }
export function rootSeen() { try { return root.objectName } catch (e) { return e.message } }
export function url() { return typeof Qt.resolvedUrl === "function" ? String(Qt.resolvedUrl("x.png")).split("/").slice(-2).join("/") : "none" }
export const obj = { a: 1, list: [1, 2] };
console.log("lib runs");
