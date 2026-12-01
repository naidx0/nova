//! With `--features codex-schema`, turns the checked-in Codex app-server JSON schemas
//! (schema/codex/*.json, from `codex app-server generate-json-schema`) into Rust types, one
//! module per schema file so equal definition names in different files cannot collide.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=schema/codex");
    #[cfg(feature = "codex-schema")]
    generate();
}

#[cfg(feature = "codex-schema")]
fn generate() {
    use std::{env, fs, path::Path};
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("schema/codex");
    let out_dir = env::var("OUT_DIR").unwrap();
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut index = String::new();
    for f in files {
        let stem = f.file_stem().unwrap().to_string_lossy().into_owned();
        let schema: schemars::schema::RootSchema =
            serde_json::from_str(&fs::read_to_string(&f).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let mut ts =
            typify::TypeSpace::new(typify::TypeSpaceSettings::default().with_struct_builder(true));
        ts.add_root_schema(schema)
            .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let name = format!("{stem}.rs");
        fs::write(Path::new(&out_dir).join(&name), ts.to_stream().to_string()).unwrap();
        index.push_str(&format!(
            "#[allow(clippy::all, dead_code, unused_imports)]\npub mod {} {{ include!(concat!(env!(\"OUT_DIR\"), \"/{name}\")); }}\n",
            snake(&stem)
        ));
    }
    fs::write(Path::new(&out_dir).join("codex_schema.rs"), index).unwrap();
}

#[cfg(feature = "codex-schema")]
fn snake(s: &str) -> String {
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                o.push('_');
            }
            o.push(c.to_ascii_lowercase());
        } else {
            o.push(c);
        }
    }
    o
}
