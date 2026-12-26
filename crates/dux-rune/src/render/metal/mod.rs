//! Our shaders as `precompile.py` compiled them for Metal. Where the library doesn't load, or has no entry for a
//! pipeline, Rune compiles the WGSL as ever.

mod table;

/// Before the first pipeline.
pub(crate) fn register() {
    rune_gpu::register_builtin_metal_library(include_bytes!("shaders.metallib"), table::SOURCES, table::FUNCTIONS);
}

#[cfg(test)]
mod tests {
    use crate::gpu::Gpu;
    use crate::render::later::Shape;
    use crate::render::quad::QuadPipeline;

    /// Makes every pipeline of our own. With `RUNE_METAL_CAPTURE` set, Rune writes them down.
    #[test]
    #[ignore = "part of the one below and of precompile.py"]
    fn capture() {
        let g = Gpu::new().unwrap();
        let quads = QuadPipeline::new(&g, true, false);
        quads.later.quads();
        quads.later.effects();
        for shape in [Shape::Plain, Shape::Clipped, Shape::Shadow, Shape::Image, Shape::Stroke, Shape::Glyph] {
            quads.later.shape(shape);
        }
    }

    #[test]
    fn the_library_is_of_these_shaders() {
        let dir = std::env::temp_dir().join(format!("dux-metal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["render::metal::tests::capture", "--ignored", "--exact"])
            .env("RUNE_METAL_CAPTURE", &dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let rows = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path());
        let mut rows: Vec<_> = rows.filter(|p| p.extension().is_some_and(|e| e == "row")).collect();
        rows.sort();
        let rows: String = rows.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(rows.lines().count() >= 7 && include_str!("table.rs").contains(&rows), "run precompile.py:\n{rows}");
    }
}
