import { shift } from "other.mjs"
export var next = (x)
=> shift(x)
export const nested = a
    => (b)
    => a * shift(b)
export function fallback(x) {
    return [x].map(v
        => shift(v))[0]
}
export const fail = (x)
    => x.missing
