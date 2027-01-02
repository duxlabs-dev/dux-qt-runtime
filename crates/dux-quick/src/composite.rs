//! Porter-Duff operations on two immutable display lists.
use crate::texture::texture_id;
use dux_scene::{Affine, Cmd, DisplayList, Paint, Rect, Sampling, ShaderCmd, ShaderProgram, TextureDef, TextureSource};
use std::cell::RefCell;
use std::rc::Rc;

fn uniform(cmds: &[Cmd], area: Rect) -> bool {
    let (r, transform) = match cmds {
        [Cmd::Rect(r)] => (r, Affine::IDENTITY),
        [Cmd::Save { transform, opacity }, Cmd::Rect(r), Cmd::Restore] if *opacity == 1.0 => (r, *transform),
        _ => return false,
    };
    let [a, b, c, d, x, y] = transform.0;
    if b != 0.0 || c != 0.0 || a == 0.0 || d == 0.0 || r.border != 0.0 || r.radii != [0.0; 4] {
        return false;
    }
    if !matches!(r.fill, Paint::Solid(_)) {
        return false;
    }
    let bounds = transform.map_rect(r.rect);
    [a, d, x, y, area.x, area.y, area.right(), area.bottom(), bounds.x, bounds.y, bounds.right(), bounds.bottom()]
        .iter()
        .all(|v| v.is_finite() && v.fract() == 0.0)
        && !area.is_empty()
        && bounds.intersect(area) == area
}

thread_local! {
    /// By mode.
    static PROGRAMS: RefCell<Vec<(&'static str, Rc<ShaderProgram>)>> = const { RefCell::new(Vec::new()) };
}

fn program(mode: &'static str) -> Result<Rc<ShaderProgram>, String> {
    if let Some(known) = PROGRAMS.with_borrow(|all| all.iter().find(|(m, _)| *m == mode).map(|(_, p)| p.clone())) {
        return Ok(known);
    }
    let expr = match mode {
        "source-in" => "s*d.a",
        "source-out" => "s*(1.-d.a)",
        "source-atop" => "s*d.a+d*(1.-s.a)",
        "destination-in" => "d*s.a",
        "destination-out" => "d*(1.-s.a)",
        "destination-atop" => "d*s.a+s*(1.-d.a)",
        "xor" => "s*(1.-d.a)+d*(1.-s.a)",
        "lighter" => "min(s+d,vec4(1.))",
        _ => return Err(format!("unsupported composition mode {mode}")),
    };
    let code = format!(
        "#version 440
layout(location=0) in vec2 qt_TexCoord0;
layout(location=0) out vec4 color;
layout(std140,binding=0) uniform buf {{ mat4 qt_Matrix; float qt_Opacity; }} ubuf;
layout(binding=1) uniform sampler2D dst;
layout(binding=2) uniform sampler2D src;
void main() {{
    vec4 s=texture(src,qt_TexCoord0), d=texture(dst,qt_TexCoord0);
    color=({expr})*ubuf.qt_Opacity;
}}"
    );
    let program = Rc::new(dux_qsb::load(None, Some(code.as_bytes())).map_err(|e| e.to_string())?);
    PROGRAMS.with_borrow_mut(|all| all.push((mode, program.clone())));
    Ok(program)
}

pub fn compose(dst: Vec<Cmd>, src: Vec<Cmd>, mode: &'static str, rect: Rect) -> Result<Vec<Cmd>, String> {
    let program = program(mode)?;
    let mut cmds = Vec::new();
    let textures = [dst, src].map(|cmds_in| {
        let id = texture_id();
        let size = (mode == "source-in" && uniform(&cmds_in, rect)).then_some((1, 1));
        cmds.push(Cmd::from(TextureDef {
            id,
            list: Rc::new(DisplayList { cmds: cmds_in }),
            source_rect: rect,
            size,
            mipmap: false,
            samples: 0,
            revision: TextureDef::ONCE,
        }));
        (TextureSource::Texture(id), Sampling::default())
    });
    let uniforms = vec![0; program.uniform_size as usize];
    cmds.push(Cmd::from(ShaderCmd { program, rect, uniforms, textures: textures.into(), blend: true, mesh: (1, 1) }));
    Ok(cmds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::{Color, RectCmd};

    fn fill(rect: Rect, alpha: f32) -> Cmd {
        Cmd::from(RectCmd {
            rect,
            radii: [0.0; 4],
            fill: Paint::Solid(Color::rgba(0.37, 0.61, 0.83, alpha)),
            border: 0.0,
            border_color: Color::TRANSPARENT,
            antialias: true,
        })
    }

    #[test]
    fn only_a_uniform_whole_operand_is_small() {
        let all = Rect::new(0.0, 0.0, 32.0, 24.0);
        for alpha in [0.5, 1.0] {
            assert!(uniform(&[fill(all, alpha)], all));
        }
        assert!(!uniform(&[fill(Rect::new(0.0, 0.0, 31.0, 24.0), 1.0)], all));
        assert!(!uniform(&[fill(Rect::new(-0.5, 0.0, 33.0, 24.0), 1.0)], all));
        for transform in [Affine::translate(0.5, 0.0), Affine::scale(1.25, 1.25), Affine::rotate(90.0)] {
            let cmds = [Cmd::Save { transform, opacity: 1.0 }, fill(all, 1.0), Cmd::Restore];
            assert!(!uniform(&cmds, all));
        }
        let mut bordered = fill(all, 1.0);
        let Cmd::Rect(r) = &mut bordered else { unreachable!() };
        r.border = 1.0;
        assert!(!uniform(&[bordered], all));
        let mut rounded = fill(all, 1.0);
        let Cmd::Rect(r) = &mut rounded else { unreachable!() };
        r.radii = [1.0; 4];
        assert!(!uniform(&[rounded], all));
        let cmds = [
            Cmd::Save { transform: Affine::scale(2.0, 2.0), opacity: 1.0 },
            fill(Rect::new(0.0, 0.0, 16.0, 12.0), 0.5),
            Cmd::Restore,
        ];
        assert!(uniform(&cmds, all));
    }

    #[test]
    fn source_in_sizes_only_the_uniform_operand() {
        let all = Rect::new(0.0, 0.0, 32.0, 24.0);
        for alpha in [0.5, 1.0] {
            for destination in [false, true] {
                for short in [false, true] {
                    let colour = vec![fill(Rect::new(0.0, 0.0, if short { 31.0 } else { 32.0 }, 24.0), alpha)];
                    let pattern = vec![fill(all, 0.5), fill(Rect::new(1.0, 1.0, 8.0, 8.0), 0.75)];
                    let (dst, src) = if destination { (colour, pattern) } else { (pattern, colour) };
                    let cmds = compose(dst, src, "source-in", all).unwrap();
                    let sizes: Vec<_> = cmds
                        .iter()
                        .filter_map(|cmd| match cmd {
                            Cmd::Texture(def) => Some(def.size),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(sizes.len(), 2);
                    assert_eq!(sizes[usize::from(!destination)], (!short).then_some((1, 1)));
                    assert_eq!(sizes[usize::from(destination)], None);
                }
            }
        }
    }
}
