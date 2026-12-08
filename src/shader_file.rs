macro_rules! include_shader_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/spvs/", $name))
    };
}

pub(crate) use include_shader_file;
