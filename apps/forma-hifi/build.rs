fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=resources/forma-hifi.rc");
        println!("cargo:rerun-if-changed=resources/forma-hifi.ico");
        println!("cargo:rerun-if-changed=resources/fonts");
        let ink = "../../vendor/folia-rust/assets/nebbia";
        for file in ["NOTICE.txt", "COPYING.txt", "ARPHICPL.TXT"] {
            println!("cargo:rerun-if-changed={ink}/{file}");
        }
        embed_resource::compile("resources/forma-hifi.rc", embed_resource::ParamsIncludeDirs(["resources", ink]))
            .manifest_required()
            .expect("compile Forma HiFi icon");
    }
}
