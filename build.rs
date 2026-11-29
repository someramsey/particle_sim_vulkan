use build_rs::{input, output};
use shader_slang::{self, Blob, Downcast};
use std::ffi::CString;

fn main() {
    output::rerun_if_changed("src/shader");

    let out_dir = input::out_dir();

    let global_session = shader_slang::GlobalSession::new().unwrap();

    let targets = [shader_slang::TargetDesc::default()
        .format(shader_slang::CompileTarget::Spirv)
        .profile(global_session.find_profile("glsl_450"))];

    let options = shader_slang::CompilerOptions::default()
        .optimization(shader_slang::OptimizationLevel::High);

    let search_path = CString::new("src/shader").unwrap();
    let search_paths = [search_path.as_ptr()];

    let session_desc = shader_slang::SessionDesc::default()
        .targets(&targets)
        .search_paths(&search_paths)
        .options(&options);

    let session = global_session
        .create_session(&session_desc)
        .expect("Failed to create slang session");

    let build = |module: &str, entry_point: &str, filename: &str| {
        let bytecode = compile_shader_module(&session, module, entry_point);

        std::fs::write(out_dir.join(filename), bytecode.as_slice())
            .expect("Failed to write into file")
    };

    build("graphics", "vertexMain", "vert.spv");
    build("graphics", "fragmentMain", "frag.spv");
    build("compute", "main", "comp.spv");
    build("debug", "vertexMain", "debug_vert.spv");
    build("debug", "fragmentMain", "debug_frag.spv");
}

fn compile_shader_module(session: &shader_slang::Session, module: &str, entry_point: &str) -> Blob {
    let module = session.load_module(module).expect("Failed to load module");

    let entry_point = module
        .find_entry_point_by_name(entry_point)
        .expect("Failed to find entry point");

    let program = session
        .create_composite_component_type(&[
            module.downcast().clone(),
            entry_point.downcast().clone(),
        ])
        .expect("Failed to assemble program");

    let linked_program = program.link().expect("Failed to link program");

    let bytecode = linked_program
        .entry_point_code(0, 0)
        .expect("Failed to cast into bytecode");

    bytecode
}
