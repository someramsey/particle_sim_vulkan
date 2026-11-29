macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/spvs/", $name))
    };
}

pub(crate) use shader;
