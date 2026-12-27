/* every form of import and export */
import * as ns from "./sub/more.mjs"; import def from "./sub/more.mjs";
import { default as again, half as h,
         late } from "./sub/more.mjs";
import { pl } from "./plain.js";
export * from "./sub/more.mjs";
export { pl, h as halve, local as renamed };
export const { p, q: [r, s = 4] } = { p: 1, q: [2] };
export var one = 1, two = 2;
let local = "local";
export function setLocal(v) { local = v }
export const short = () => ({ late, h: h(4), def });
export const tag = (parts, ...v) => parts.join("|") + v.join();
export function shadow(late) { const h = 1; return late + h }
export function self() { return this === undefined }
export function callHalf() { return h(9) + again + ns.late + tag`a${def}b` }
export function where() { throw new Error("here") }
export default class { name() { return "K" } }
