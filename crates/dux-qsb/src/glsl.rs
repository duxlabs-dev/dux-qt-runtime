use super::*;

pub(crate) fn tokens(src: &str) -> Vec<(usize, &str)> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let s = &src[i..];
        if s.starts_with("//") {
            i += s.find('\n').unwrap_or(s.len());
            continue;
        }
        if let Some(rest) = s.strip_prefix("/*") {
            i += rest.find("*/").map_or(s.len(), |n| n + 4);
            continue;
        }
        let c = s.chars().next().unwrap();
        let start = i;
        i += c.len_utf8();
        if c.is_whitespace() {
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            while i < src.len() && (src.as_bytes()[i].is_ascii_alphanumeric() || src.as_bytes()[i] == b'_') {
                i += 1;
            }
        }
        result.push((start, &src[start..i]));
    }
    result
}
// Keep newlines and comments intact so naga diagnostics refer to the input.
pub fn prepare(src: &str) -> Result<String> {
    let tokens = tokens(src);
    let mut edits = BTreeMap::new();
    let mut samplers = vec![];
    let mut helpers = vec![];
    let at = |i: usize| tokens.get(i).map_or("", |t| t.1);
    // Host-shareable GLSL booleans use a 32-bit slot, as in glslang SPIR-V.
    let mut block = false;
    for (i, &(_, t)) in tokens.iter().enumerate() {
        if t == "{" && i >= 2 && at(i - 2) == "uniform" {
            block = true;
        }
        if t == "}" {
            block = false;
        }
        if block && t == "bool" {
            edits.insert(i, "uint".into());
            let names: Vec<_> = (i + 1..tokens.len())
                .take_while(|&j| at(j) != ";")
                .filter(|&j| j == i + 1 || at(j - 1) == ",")
                .map(at)
                .collect();
            let end = (i..tokens.len()).find(|&j| at(j) == "}").ok_or("unterminated uniform block")?;
            let instance = at(end + 1);
            for j in end + 2..tokens.len() {
                if !names.contains(&at(j)) {
                    continue;
                }
                let start = if instance == ";" {
                    j
                } else if at(j - 1) == "." && at(j - 2) == instance {
                    j - 2
                } else {
                    continue;
                };
                let last = if at(j + 1) == "[" { closing(&tokens, j + 1)? } else { j };
                edits.entry(start).or_insert_with(|| at(start).to_string()).insert(0, '(');
                edits.entry(last).or_insert_with(|| at(last).to_string()).push_str(" != 0u)");
            }
        }
    }
    for (i, &(pos, t)) in tokens.iter().enumerate() {
        if t != "sampler2D" || at(i + 1) == "(" {
            continue;
        }
        let name = at(i + 1);
        let line = || src[..pos].matches('\n').count() + 1;
        if i > 0 && at(i - 1) == "uniform" {
            let binding = (0..i)
                .rev()
                .take_while(|&j| at(j) != ";")
                .find(|&j| at(j) == "binding")
                .and_then(|j| at(j + 2).parse().ok())
                .ok_or_else(|| Error(format!("line {}: expected sampler binding", line())))?;
            edits.insert(
                i + 1,
                format!("{name}; layout(binding={}) uniform sampler dux_s_{name}", sampler_binding(binding)?),
            );
        } else {
            edits.insert(i + 1, format!("{name}, sampler dux_s_{name}"));
            helpers.extend((1..i).rev().find(|&j| at(j) == "(").map(|j| at(j - 1)));
        }
        edits.insert(i, "texture2D".into());
        samplers.push((name, i..scope_end(&tokens, i)));
    }
    let within = |scopes: &[(&str, std::ops::Range<usize>)], name: &str, i: usize| {
        scopes.iter().any(|(n, scope)| *n == name && scope.contains(&i))
    };
    let mut hidden = vec![];
    let mut parens = 0_usize;
    for (i, &(_, t)) in tokens.iter().enumerate().skip(2) {
        match t {
            "(" => parens += 1,
            ")" => parens = parens.saturating_sub(1),
            _ => {}
        }
        if at(i - 1) == "." || edits.contains_key(&i) || !within(&samplers, t, i) || within(&hidden, t, i) {
            continue;
        }
        // All that can be done with a sampler is to pass it on. Else this declares something of the same name.
        let passed = parens > 0 && matches!(at(i - 1), "(" | ",") || at(i - 2) == "define";
        if !passed {
            hidden.push((t, i..scope_end(&tokens, i)));
            continue;
        }
        let callee = at(i - 2);
        let builtin = (callee.starts_with("texture") || callee == "texelFetch") && !helpers.contains(&callee);
        let pair = format!("{t}, dux_s_{t}");
        edits.insert(i, if builtin { format!("sampler2D({pair})") } else { pair });
    }
    let mut source = String::new();
    let mut last = 0;
    for (i, value) in edits {
        let &(start, old) = tokens.get(i).ok_or("incomplete sampler declaration")?;
        source.push_str(&src[last..start]);
        source.push_str(&value);
        last = start + old.len();
    }
    source.push_str(&src[last..]);
    Ok(source)
}

/// Where a name declared at `start` ends: with the block around it, or, in parentheses, with what follows these.
fn scope_end(tokens: &[(usize, &str)], start: usize) -> usize {
    let mut depth = 0_usize;
    let mut left_parens = false;
    for (i, &(_, t)) in tokens.iter().enumerate().skip(start) {
        match t {
            "(" | "[" | "{" => depth += 1,
            ")" if depth == 0 => left_parens = true,
            "}" if depth == usize::from(left_parens) => return i,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            ";" if left_parens && depth == 0 => return i,
            _ => {}
        }
    }
    tokens.len()
}

fn closing(tokens: &[(usize, &str)], start: usize) -> Result<usize> {
    let mut depth = 0;
    for (i, &(_, t)) in tokens.iter().enumerate().skip(start) {
        if t == "[" {
            depth += 1;
        }
        if t == "]" {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    Err("missing array subscript terminator".into())
}

// WGSL has no explicit array stride. Widen narrow std140 elements to a
// full slot, projecting the original lanes after each indexed read.
pub fn pad_arrays(wgsl: String) -> Result<String> {
    let toks = tokens(&wgsl);
    let mut changes = BTreeMap::new();
    let mut arrays = HashMap::new();
    for decl in toks.windows(8) {
        if decl[0].1 != "var" || decl[2].1 != "uniform" {
            continue;
        }
        let (var, ty) = (decl[4].1, decl[6].1);
        let start =
            toks.windows(2).position(|w| w[0].1 == "struct" && w[1].1 == ty).ok_or("expected WGSL uniform struct")?;
        for field in toks[start..].windows(8).take_while(|w| w[0].1 != "}") {
            if field[1].1 != ":" || field[2].1 != "array" {
                continue;
            }
            let (replacement, swizzle) = match field[4].1 {
                "i32" | "u32" | "f32" => (format!("vec4<{}>", field[4].1), ".x"),
                "vec2" => ("vec4".into(), ".xy"),
                _ => continue,
            };
            changes.insert(field[4].0, (field[4].1.len(), replacement));
            arrays.insert((var, field[0].1), swizzle);
        }
    }
    for (i, w) in toks.windows(4).enumerate() {
        if w[1].1 == "."
            && w[3].1 == "["
            && let Some(s) = arrays.get(&(w[0].1, w[2].1))
        {
            let end = closing(&toks, i + 3)?;
            changes.insert(toks[end].0 + 1, (0, s.to_string()));
        }
    }
    let mut out = wgsl;
    for (pos, (len, value)) in changes.into_iter().rev() {
        out.replace_range(pos..pos + len, &value);
    }
    Ok(out)
}
