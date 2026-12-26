#!/usr/bin/env python3
"""Compiles this crate's shaders for Metal ahead of time, into `shaders.metallib` and `table.rs` beside this script.

Without them macOS compiles each one from source at every start, for some 80 ms. Run it on a Mac after a change to
one of the `.wgsl` files or to a pipeline, or of the Rune in use; a test says when that is due.

With Xcode's Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`) the library is for macOS 13 and later.
Without it, Metal itself compiles the source, through pyobjc-core, but only for this macOS and later: older ones then
compile at every start as if there were no library.
"""
import os, pathlib, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
TEST = "render::metal::tests::capture"


def with_toolchain(source):
    metal = ["xcrun", "-sdk", "macosx", "metal"]
    if subprocess.run([*metal, "--version"], capture_output=True).returncode:
        return None
    with tempfile.TemporaryDirectory() as to:
        (pathlib.Path(to) / "all.metal").write_text(source)
        flags = "-std=metal3.0 -mmacosx-version-min=13.0 -fpreserve-invariance -O2 -Wno-unused-const-variable".split()
        subprocess.run([*metal, *flags, "all.metal", "-o", "all.metallib"], cwd=to, check=True)
        return (pathlib.Path(to) / "all.metallib").read_bytes()


def with_metal(source):
    import objc

    functions = {}
    path = "/System/Library/Frameworks/Metal.framework"
    bundle = objc.loadBundle("Metal", {}, path, scan_classes=False)
    objc.loadBundleFunctions(bundle, functions, [("MTLCreateSystemDefaultDevice", b"@")])
    new = b"newLibraryWithSource:options:error:"
    objc.registerMetaDataForSelector(b"_MTLDevice", new, {"arguments": {4: {"type_modifier": b"o"}}})
    options = objc.lookUpClass("MTLCompileOptions").alloc().init()
    # As Rune's own: the least it runs with, on macOS 13.
    options.setLanguageVersion_(3 << 16)
    options.setPreserveInvariance_(True)
    device = functions["MTLCreateSystemDefaultDevice"]()
    library, error = device.newLibraryWithSource_options_error_(source, options, None)
    if library is None:
        sys.exit(f"Metal: {error}")
    return bytes(library.libraryDataContents())


def main():
    with tempfile.TemporaryDirectory() as to:
        test = ["cargo", "test", "-q", "-p", "dux-rune", "--lib", TEST, "--", "--ignored", "--exact"]
        subprocess.run(test, env=os.environ | {"RUNE_METAL_CAPTURE": to}, cwd=HERE, check=True)
        to = pathlib.Path(to)
        sources = sorted(p.stem for p in to.glob("*.source"))
        rows = [p.read_text() for p in sorted(to.glob("*.row"))]
        source = "\n".join(p.read_text() for p in sorted(to.glob("*.metal")))
        library = with_toolchain(source) or with_metal(source)
    names = "".join(f'    "{s}",\n' for s in sources)
    (HERE / "table.rs").write_text(
        "// Written by precompile.py: the hashes of the shaders' WGSL, and what is in the library for each pipeline.\n"
        f"pub const SOURCES: &[&str] = &[\n{names}];\n\n"
        "#[rustfmt::skip]\n"
        f"pub const FUNCTIONS: &[rune_gpu::BuiltinMetalFunction] = &[\n{''.join(rows)}];\n"
    )
    (HERE / "shaders.metallib").write_bytes(library)
    print(f"{len(rows)} functions of {len(sources)} shaders, {len(library)} bytes")


main()
