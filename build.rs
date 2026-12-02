use build_rs::{input, output};
use shader_slang::{self, Blob, Downcast, EntryPoint, Module, Session};
use std::{ffi::CString, path::Path};

const SHADERS_SRC: &str = "src/shader";

fn main() {
    output::rerun_if_changed(SHADERS_SRC);

    let out_dir = input::out_dir().join("spvs");

    std::fs::create_dir_all(&out_dir).expect("Failed to create out directory");

    let session = create_slangc_session();

    for module_path in shader_modules(Path::new(SHADERS_SRC), None) {
        let dotted_name = module_path.replace('/', ".");

        let module = session
            .load_module(&format!("{module_path}.slang"))
            .expect("Failed to load module");

        for entry_point in module.entry_points() {
            let entry_name = entry_point.function_reflection().name();
            let file_name = format!("{dotted_name}.{entry_name}.spv");

            let bytecode = compile(&session, &module, &entry_point);

            std::fs::write(out_dir.join(file_name), bytecode.as_slice())
                .expect("Failed to write shader");
        }
    }
}

fn create_slangc_session() -> Session {
    let global_session = shader_slang::GlobalSession::new().unwrap();

    let targets = [shader_slang::TargetDesc::default()
        .format(shader_slang::CompileTarget::Spirv)
        .profile(global_session.find_profile("spirv_1_5"))];

    let options = shader_slang::CompilerOptions::default()
        .optimization(shader_slang::OptimizationLevel::High);

    let search_path = CString::new(SHADERS_SRC).unwrap();
    let search_paths = [search_path.as_ptr()];

    let session_desc = shader_slang::SessionDesc::default()
        .targets(&targets)
        .search_paths(&search_paths)
        .options(&options);

    global_session
        .create_session(&session_desc)
        .expect("Failed to create slang session")
}

fn shader_modules(directory: &Path, prefix: Option<&str>) -> Vec<String> {
    std::fs::read_dir(directory)
        .expect("Failed to read shader directory")
        .filter_map(Result::ok)
        .flat_map(|entry| {
            let prefix = prefix.unwrap_or("");
            let name = entry.file_name().to_string_lossy().into_owned();

            if entry.path().is_dir() {
                shader_modules(&entry.path(), Some(&format!("{prefix}{name}/")))
            } else {
                name.strip_suffix(".slang")
                    .map(|stem| format!("{prefix}{stem}"))
                    .into_iter()
                    .collect()
            }
        })
        .collect()
}

fn compile(session: &Session, module: &Module, entry_point: &EntryPoint) -> Blob {
    let program = session
        .create_composite_component_type(&[
            module.downcast().clone(),
            entry_point.downcast().clone(),
        ])
        .expect("Failed to assemble program");

    program
        .link()
        .expect("Failed to link program")
        .entry_point_code(0, 0)
        .expect("Failed to cast into bytecode")
}
