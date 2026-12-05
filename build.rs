fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=proto/base.proto");
    println!("cargo:rerun-if-changed=proto/commands.proto");
    println!("cargo:rerun-if-changed=proto/config.proto");
    prost_build::compile_protos(
        &[
            "proto/base.proto",
            "proto/commands.proto",
            "proto/config.proto",
        ],
        &["proto"],
    )?;
    Ok(())
}
