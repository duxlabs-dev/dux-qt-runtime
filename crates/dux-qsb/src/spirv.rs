//! Split each UniformConstant pointer to OpTypeSampledImage into two
//! pointers. Keep the original ID for the image, reconstruct the pair at
//! OpLoad, and expand calls and parameters together.
use super::*;
use ::spirv::{Decoration, Op};
use std::collections::HashMap;

fn emit(out: &mut Vec<u32>, op: Op, args: &[u32]) -> Result<()> {
    ensure(args.len() < 65535, "oversized instruction")?;
    out.push(((args.len() + 1) as u32) << 16 | op as u32);
    out.extend(args);
    Ok(())
}
pub fn translate(bytes: &[u8]) -> Result<naga::Module> {
    ensure(bytes.len() >= 20 && bytes.len().is_multiple_of(4), "bad SPIR-V size")?;
    let words: Vec<_> = bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    let mut out = words[..5].to_vec();
    let mut next = out[3];
    ensure(next < 1 << 22, "invalid SPIR-V id bound")?;
    let mut fresh = || {
        let n = next;
        next += 1;
        n
    };
    let mut instructions = vec![];
    let mut rest = &words[5..];
    let mut images = HashMap::new();
    let mut pointers = HashMap::new();
    let mut pairs = HashMap::new();
    while let Some(&header) = rest.first() {
        let len = (header >> 16) as usize;
        ensure(len > 0 && len <= rest.len(), "invalid SPIR-V instruction")?;
        let op = Op::from_u32(header & 65535).ok_or("unknown SPIR-V opcode")?;
        let args = &rest[1..len];
        rest = &rest[len..];
        match (op, args) {
            (Op::TypeSampledImage, &[ty, image]) => {
                images.insert(ty, image);
            }
            (Op::TypePointer, &[ptr, 0, ty]) if images.contains_key(&ty) => {
                pointers.insert(ptr, images[&ty]);
            }
            (Op::Variable | Op::FunctionParameter, [ptr, id, ..]) if pointers.contains_key(ptr) => {
                pairs.insert(*id, fresh());
            }
            _ => {}
        }
        instructions.push((op, args));
    }
    let sampler = fresh();
    let sampler_ptr = fresh();
    let mut declared = false;
    for (op, args) in instructions {
        match (op, args) {
            (Op::Decorate, &[id, dec, value])
                if pairs.contains_key(&id)
                    && matches!(Decoration::from_u32(dec), Some(Decoration::Binding | Decoration::DescriptorSet)) =>
            {
                emit(
                    &mut out,
                    Op::Decorate,
                    &[pairs[&id], dec, if dec == Decoration::Binding as u32 { sampler_binding(value)? } else { value }],
                )?;
            }
            (Op::TypePointer, &[ptr, 0, _]) if pointers.contains_key(&ptr) => {
                if !declared {
                    emit(&mut out, Op::TypeSampler, &[sampler])?;
                    emit(&mut out, Op::TypePointer, &[sampler_ptr, 0, sampler])?;
                    declared = true;
                }
                emit(&mut out, Op::TypePointer, &[ptr, 0, pointers[&ptr]])?;
                continue;
            }
            (Op::Variable | Op::FunctionParameter, [_, id, ..]) if pairs.contains_key(id) => {
                emit(&mut out, op, args)?;
                let mut other = vec![sampler_ptr, pairs[id]];
                if op == Op::Variable {
                    other.push(0);
                }
                emit(&mut out, op, &other)?;
                continue;
            }
            (Op::TypeFunction | Op::FunctionCall, _) => {
                let start = if op == Op::TypeFunction { 2 } else { 3 };
                let mut expanded = vec![];
                for (i, &id) in args.iter().enumerate() {
                    expanded.push(id);
                    if i >= start {
                        if op == Op::TypeFunction && pointers.contains_key(&id) {
                            expanded.push(sampler_ptr);
                        }
                        if op == Op::FunctionCall
                            && let Some(s) = pairs.get(&id)
                        {
                            expanded.push(*s);
                        }
                    }
                }
                emit(&mut out, op, &expanded)?;
                continue;
            }
            (Op::Load, [ty, id, ptr, ..]) if images.contains_key(ty) && pairs.contains_key(ptr) => {
                let image = fresh();
                let s = fresh();
                emit(&mut out, Op::Load, &[images[ty], image, *ptr])?;
                emit(&mut out, Op::Load, &[sampler, s, pairs[ptr]])?;
                emit(&mut out, Op::SampledImage, &[*ty, *id, image, s])?;
                continue;
            }
            _ => {}
        }
        emit(&mut out, op, args)?;
    }
    out[3] = next;
    let options = naga::front::spv::Options { adjust_coordinate_space: false, ..Default::default() };
    naga::front::spv::Frontend::new(out.into_iter(), &options).parse().map_err(err)
}
