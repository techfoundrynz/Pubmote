fn main() {
    let r = "../../../firmware/src/slint";
    slint_build::compile_with_config(
        format!("{r}/app-window.slint"),
        slint_build::CompilerConfiguration::new()
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer)
            .with_include_paths(vec![r.into(), format!("{r}/ui").into()]),
    )
    .unwrap();
}
