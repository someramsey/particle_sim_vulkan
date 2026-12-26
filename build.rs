use build_rs::{input, output};
use shaderc::{CompileOptions, Compiler, EnvVersion, OptimizationLevel, ShaderKind, TargetEnv};
use std::{fs, path::Path};

const SHADERS_SRC: &str = "shaders";

fn main() {
    output::rerun_if_changed(SHADERS_SRC);

    let out_dir = input::out_dir().join("spvs");
    fs::create_dir_all(&out_dir).expect("Failed to create out directory");

    let mut options = CompileOptions::new().expect("Failed to create options");

    options.set_target_env(TargetEnv::Vulkan, EnvVersion::Vulkan1_2 as u32);
    options.set_optimization_level(OptimizationLevel::Performance);
    options.set_include_callback(|requested, _include_type, requesting, _depth| {
        let path = Path::new(requesting)
            .parent()
            .ok_or("Including file has no parent directory")?
            .join(requested);

        let content = fs::read_to_string(&path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;

        Ok(shaderc::ResolvedInclude {
            resolved_name: path.to_string_lossy().into_owned(),
            content,
        })
    });

    let compiler = Compiler::new().expect("Failed to create compiler");
    compile_dir(&compiler, &options, Path::new(SHADERS_SRC), &out_dir);
}

fn compile_dir(compiler: &Compiler, options: &CompileOptions, dir: &Path, out_dir: &Path) {
    for entry in fs::read_dir(dir).expect("Failed to read shader directory") {
        let path = entry.expect("Failed to read entry").path();

        if path.is_dir() {
            compile_dir(compiler, options, &path, out_dir);
            continue;
        }

        let kind = match path.extension().and_then(|e| e.to_str()) {
            Some("vert") => ShaderKind::Vertex,
            Some("frag") => ShaderKind::Fragment,
            Some("comp") => ShaderKind::Compute,
            _ => continue,
        };

        let source = fs::read_to_string(&path).expect("Failed to read shader");
        let artifact = compiler
            .compile_into_spirv(
                &source,
                kind,
                &path.to_string_lossy(),
                "main",
                Some(options),
            )
            .unwrap_or_else(|e| panic!("{e}"));

        let name = path
            .strip_prefix(SHADERS_SRC)
            .expect("Shader outside source directory")
            .to_string_lossy()
            .replace(['/', '\\'], ".");

        fs::write(out_dir.join(format!("{name}.spv")), artifact.as_binary_u8())
            .expect("Failed to write shader");
    }
}
