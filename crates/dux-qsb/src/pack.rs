//! Observed with qsb 6.4 and 6.12 (--qsbversion 64, 65 and latest).
use super::*;
use flate2::{Decompress, FlushDecompress, Status};

pub(crate) struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("truncated data")?;
        self.0 = b;
        Ok(a)
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.word()?;
        if n == u32::MAX {
            return Ok(&[]);
        }
        self.take(n as usize)
    }
    fn name(&mut self) -> Result<String> {
        let b = self.bytes()?;
        ensure(b.len() % 2 == 0, "odd UTF-16 length")?;
        char::decode_utf16(b.as_chunks::<2>().0.iter().copied().map(u16::from_be_bytes))
            .collect::<std::result::Result<_, _>>()
            .map_err(err)
    }
    fn io(&mut self, v: u32, interface: bool) -> Result<(String, u32)> {
        let name = self.name()?;
        self.take(8)?;
        let binding = self.word()?;
        self.take(12)?;
        let dims = self.word()?;
        self.take(dims as usize * 4)?;
        if v >= 8 {
            self.take(1)?;
        }
        if interface && v >= 9 {
            ensure(self.word()? == 0, "struct I/O unsupported")?;
        }
        Ok((name, binding))
    }
}

#[derive(Default)]
pub struct Names {
    pub members: Vec<(String, u32)>,
    pub textures: BTreeMap<u32, String>,
}

pub fn parse(data: &[u8], stage: ShaderStage) -> Result<(naga::Module, Names)> {
    let mut stream = Reader(data);
    let size = stream.word()? as usize;
    ensure(size <= LIMIT, "oversized shader pack")?;
    let mut buf = vec![0; size];
    let mut decoder = Decompress::new(true);
    let status = decoder.decompress(stream.0, &mut buf, FlushDecompress::Finish).map_err(err)?;
    ensure(
        status == Status::StreamEnd
            && decoder.total_out() == size as u64
            && decoder.total_in() == stream.0.len() as u64,
        "invalid compressed shader pack",
    )?;
    let mut r = Reader(&buf);
    let v = r.word()?;
    ensure(matches!(v, 6 | 8 | 9), "unsupported QSB version")?;
    ensure(r.word()? == if stage == ShaderStage::Vertex { 0 } else { 4 }, "wrong QSB stage")?;
    for _ in 0..2 {
        for _ in 0..r.word()? {
            r.io(v, true)?;
        }
    }
    let mut names = Names::default();
    let blocks = r.word()?;
    ensure(blocks <= 1, "multiple uniform blocks")?;
    if blocks == 1 {
        r.name()?;
        r.name()?;
        r.take(12)?;
        for _ in 0..r.word()? {
            let name = r.name()?;
            r.word()?;
            let offset = r.word()?;
            r.word()?;
            let dims = r.word()?;
            r.take(dims as usize * 4 + 8)?;
            ensure(r.take(1)? == [0] && r.word()? == 0, "row-major or nested uniforms unsupported")?;
            names.members.push((name, offset));
        }
    }
    ensure(r.word()? == 0 && r.word()? == 0, "push constants or storage buffers unsupported")?;
    for _ in 0..r.word()? {
        let (name, binding) = r.io(v, false)?;
        names.textures.insert(binding, name);
    }
    // Storage images, workgroup size, separate resources and (since 6.5)
    // tessellation metadata. Builtin lists are variable length.
    r.take(if v == 6 { 24 } else { 40 })?;
    if v >= 8 {
        for _ in 0..2 {
            for _ in 0..r.word()? {
                if v == 8 {
                    r.take(4)?;
                } else {
                    r.take(8)?;
                    let n = r.word()?;
                    r.take(n as usize * 4)?;
                }
            }
        }
    }
    let mut code = None;
    let count = r.word()?;
    ensure((1..=1024).contains(&count), "invalid shader count")?;
    for _ in 0..count {
        let language = r.word()?;
        let version = r.word()?;
        let flags = r.word()?;
        let variant = r.word()?;
        let bytes = r.bytes()?;
        let entry = r.bytes()?;
        if (language, version, flags, variant) == (0, 100, 0, 0) && entry == b"main" {
            code = Some(bytes);
        }
    }
    // Native binding maps are irrelevant to Vulkan.
    ensure(r.0.len() >= if v == 6 { 8 } else { 12 }, "missing binding maps")?;
    Ok((super::spirv::translate(code.ok_or("missing standard SPIR-V main")?)?, names))
}
