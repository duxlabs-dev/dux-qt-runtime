// SPDX-License-Identifier: LGPL-3.0-only
//! A bar redraw is not evidence that the context menu opened.
fn stamp(line: &str) -> Option<i64> {
    let ms = line.split_once(']')?.0.strip_prefix('[')?.trim().parse::<f64>().ok()?;
    Some((ms * 1000.).round() as i64)
}

/// WAYLAND_DEBUG of a new libwayland, `[HH:MM:SS.us] {queue}  -> type#id`, as older ones write it: `[ms]  -> type@id`.
/// The lines may be quoted in a trace.
pub fn log(text: &str) -> String {
    text.split_inclusive('\n').map(line).collect()
}

fn line(line: &str) -> String {
    let stamps = line.match_indices('[').filter_map(|(at, _)| Some((at, line[at + 1..].split_once("] ")?)));
    let Some((at, ms, rest)) = stamps.filter_map(|(at, (time, rest))| Some((at, clock(time)?, rest))).next() else {
        return line.into();
    };
    let rest = rest.strip_prefix('{').and_then(|queue| queue.split_once("} ")).map_or(rest, |(_, rest)| rest);
    let mut quoted = false;
    let ids = rest.chars().map(|c| {
        quoted ^= c == '"';
        if c == '#' && !quoted { '@' } else { c }
    });
    format!("{}[{ms:.3}] {}", &line[..at], ids.collect::<String>())
}

fn clock(time: &str) -> Option<f64> {
    let mut parts = time.split(':').map(|part| part.parse::<f64>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    Some(((hours * 60. + minutes) * 60. + seconds) * 1000.)
}

pub fn elapsed(log: &str) -> Result<i64, &'static str> {
    let mut pressed = false;
    let mut released = None;
    let mut layer = None;
    for line in log.lines() {
        if line.contains("] wl_pointer@") && line.contains(".button(") {
            if line.ends_with(", 273, 1)") {
                pressed = true;
            } else if pressed && line.ends_with(", 273, 0)") {
                released = stamp(line);
            }
        }
        if line.contains(".get_layer_surface(")
            && line.contains("\"dms:bar-editor\"")
            && let Some((_, tail)) = line.split_once(", wl_surface@")
            && let Some((id, _)) = tail.split_once(',')
        {
            layer = Some(format!(" -> wl_surface@{id}.attach(wl_buffer"));
        }
        if let Some(start) = released
            && layer.as_ref().is_some_and(|s| line.contains(s))
            && let Some(end) = stamp(line)
        {
            return Ok((end - start).rem_euclid(1i64 << 32));
        }
    }
    Err(if !pressed {
        "missing right press"
    } else if released.is_none() {
        "missing right release"
    } else if layer.is_none() {
        "complete click without editor layer"
    } else {
        "editor did not attach"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_lines_read_as_old_ones() {
        let new = concat!(
            "[00:01:02.003004] {Default Queue}  -> wl_display#1.sync(new id wl_callback#2)\n",
            "[00:01:02.003004] {Default Queue} wl_callback#2.done(7)\n",
            "7 1.5 write(2</client>, \"[00:01:02.003004] {a}  -> xdg_toplevel#3.set_title(\\\"a #1\\\")\\n\", 9) = 9\n",
        );
        let old = concat!(
            "[62003.004]  -> wl_display@1.sync(new id wl_callback@2)\n",
            "[62003.004] wl_callback@2.done(7)\n",
            "7 1.5 write(2</client>, \"[62003.004]  -> xdg_toplevel@3.set_title(\\\"a #1\\\")\\n\", 9) = 9\n",
        );
        assert_eq!(log(new), old);
        assert_eq!(log(old), old);
    }
    #[test]
    fn only_a_complete_click_and_the_editors_own_buffer_count() {
        let press = "[ 1.100] wl_pointer@2.button(5, 6, 273, 1)\n";
        let click = format!("{press}[ 2.110] wl_pointer@2.button(6, 6, 273, 0)\n");
        let layer = format!(
            "{click}[3.100]  -> zwlr_layer_shell_v1@1.get_layer_surface(new id zwlr_layer_surface_v1@3, wl_surface@9, nil, 3, \"dms:bar-editor\")\n"
        );
        let bar = "[4.110]  -> wl_surface@8.attach(wl_buffer@1, 0, 0)\n";
        assert_eq!(elapsed(&format!("{press}{bar}")), Err("missing right release"));
        assert_eq!(elapsed(&format!("{click}{bar}")), Err("complete click without editor layer"));
        assert_eq!(elapsed(&format!("{layer}{bar}")), Err("editor did not attach"));
        assert_eq!(elapsed(&format!("{layer}{}", bar.replace("@8.", "@9."))), Ok(2000));
    }
}
