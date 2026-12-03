fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=resources/forma-hifi.rc");
        println!("cargo:rerun-if-changed=resources/forma-hifi.ico");
        embed_resource::compile("resources/forma-hifi.rc", embed_resource::ParamsIncludeDirs(["resources"]))
            .manifest_required()
            .expect("compile Forma HiFi icon");
    }
}
