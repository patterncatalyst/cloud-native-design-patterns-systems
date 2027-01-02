//! Generates the tonic client and server code from `../proto/inventory.proto`.
//!
//! `protoc` comes from the `protoc-bin-vendored` crate, so the build needs no
//! system protobuf package. The path is handed to prost through its config, not
//! through the `PROTOC` environment variable.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    // prost-build does not emit this itself, and it must precede the fallible call.
    println!("cargo::rerun-if-changed=../proto/inventory.proto");
    let mut config = tonic_prost_build::Config::new();
    config.protoc_executable(protoc_bin_vendored::protoc_bin_path()?);
    tonic_prost_build::configure().compile_with_config(
        config,
        &["../proto/inventory.proto"],
        &["../proto"],
    )?;
    Ok(())
}
