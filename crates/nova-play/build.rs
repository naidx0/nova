mod source;

use std::{env, fs, path::PathBuf};

fn main() {
    let mut names = vec![];
    let mut functions = String::new();
    for &(file, ty, prefix) in source::INPUTS {
        let path = format!("../{file}");
        println!("cargo:rerun-if-changed={path}");
        let code = fs::read_to_string(&path).unwrap_or_else(|_| panic!("cannot read {path}"));
        let mut arms = String::new();
        for (leaf, pattern) in source::variants(&code, ty) {
            let name = format!("{prefix}{leaf}");
            if let Some((take, into)) = source::branch(ty, &leaf) {
                arms.push_str(&format!("{ty}::{leaf}{take} => Self::{into},\n"));
            } else {
                arms.push_str(&format!("{ty}::{leaf}{pattern} => Self::{name},\n"));
                names.push(name);
            }
        }
        // The phone's Action is private. Its public entry point reads JSON.
        if ty != "Action" {
            let f = ty.to_lowercase();
            functions.push_str(&format!("pub fn {f}(value: &{ty}) -> Self {{ match value {{ {arms} }} }}\n"));
        }
    }
    let list = names.iter().map(|name| format!("Self::{name}")).collect::<Vec<_>>().join(",");
    let variants = names.join(",");
    let generated = format!(
        "#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        pub enum Verb {{ {variants} }}
        impl Verb {{
            pub const ALL: &'static [Self] = &[{list}];
            {functions}
        }}"
    );
    let dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo output"));
    fs::write(dir.join("verbs.rs"), generated).expect("write action list");
}
