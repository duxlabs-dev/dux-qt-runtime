//! Texts beyond ASCII read by position (`src/wide.rs`), against arrays of their code units.
#![cfg(feature = "compiler")]
use psychoscript::*;

/// What `positions.js` makes of a seed.
fn check(seed: u32, rounds: u32) -> String {
    let js = format!("{}\nreturn check({seed}, {rounds});", include_str!("positions.js"));
    let mut s = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    s.enter(|c| {
        let v = c.eval_module(&js, "positions.js").unwrap_or_else(|e| panic!("{:?}", c.error_info(e)));
        c.text(v).unwrap().to_string()
    })
    .unwrap()
}

#[test]
fn random_texts_read_as_their_code_units() {
    // The sums are those of Qt 6.12.1.
    for (seed, sum) in [(1, "-1541917662"), (2, "-1739456875"), (3, "986475130"), (4, "364289014")] {
        assert_eq!(check(seed, 100), sum, "seed {seed}");
    }
}

#[test]
fn loops_over_a_long_text_are_not_quadratic() {
    // 130000 code units. A loop takes a fraction of a second, and minutes if each step walks the text or copies it.
    let text = "let t = 'é'; for (let i = 0; i < 10000; ++i) t += '<b>x</b> ' + i % 10 + '😀日 ';";
    let loops = [
        "for (let i = 0; i < t.length; ++i) if (t[i] == '' || t.charAt(i) == '' || t.at(-i) == '') throw i;",
        "for (let i = 0; i < t.length; ++i) if (t.charCodeAt(i) == 0 || t.codePointAt(i) == 0) throw i;",
        "for (let i = 0; i < t.length; i += 9) if (t.slice(i, i + 9) == t.substring(i + 1, i + 2)) throw i;",
        "for (let i = 0; (i = t.indexOf('<', i)) >= 0; ++i) if (!t.startsWith('<', i)) throw i;",
        "for (let i = t.length; i > 0 && (i = t.lastIndexOf('日', i - 1)) >= 0;) ;",
        "const r = /<(b)>/g; let n = 0; while (r.exec(t)) ++n; if (n != 10000) throw n;",
        // A text that grows, and the one it began as.
        "let s = t; for (let i = 0; i < 20000; ++i) { s += 'é'; if (s[s.length - 1] != 'é' || s[70] != t[70]) throw i; }",
    ];
    let rt = Runtime::make().limits(Limits {
        timeout_ms: Some(8000),
        // Whatever else the machine does.
        clock: Clock::ThreadCpu,
        ..Limits::default()
    });
    for js in loops {
        let run = rt.execute(&format!("{text} {js}"));
        assert!(run.result.is_ok(), "{js} {:?}", run.result);
    }
}

#[test]
fn a_new_text_is_not_read_as_the_one_it_replaces() {
    // The collector gives the ids and buffers of dropped texts to those made next, all of 200 bytes here.
    let js = "
        let wrong = 0;
        for (let round = 0; round < 12; ++round) {
            const c = String.fromCharCode(0x430 + round), half = c.repeat(50);
            let texts = [];
            for (let i = 0; i < 8; ++i) texts.push(i % 2 ? half + half : c.repeat(100));
            for (const t of texts) if (t.slice(70, 72) !== c + c) ++wrong;
            // Enough for them to be collected before the next ones are made.
            texts = [];
            for (let i = 0; i < 150000; ++i) texts.push([i]);
        }
        if (wrong) throw wrong;";
    let run = Runtime::make().execute(js);
    assert!(run.result.is_ok(), "{:?}", run.result);
}
