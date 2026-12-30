//! The code of a Nova that is out already, reading the lists that a new one could want. One line for each list.
use nova_setup::{Home, No, Places, Reply, SYSTEM, Source, Version, public, signed};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{Cursor, Write},
    path::Path,
};

const KEY: [u8; 32] = [7; 32];

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn entry(system: &str, name: &str, bytes: &[u8], more: &str) -> String {
    format!(r#"{{"system":"{system}","name":"{name}","size":{},"sha256":"{}"{more}}}"#, bytes.len(), hex(bytes))
}

fn main() {
    let folder = std::env::args().nth(1).unwrap();
    let folder = Path::new(&folder);
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("NOVA_SETUP_TRY", folder) };
    let program: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
    let newer: Vec<u8> = (0..2_500_000u32).map(|i| (i % 241) as u8).collect();
    let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    gz.write_all(&program).unwrap();
    let gz = gz.finish().unwrap();
    let raw = entry(SYSTEM, "Nova.exe", &program, "");
    let packed = entry(&format!("{SYSTEM}-gz"), "Nova.exe.gz", &gz, "");
    let field = format!(
        r#","gz":{{"name":"Nova.exe.gz","size":{},"sha256":"{}"}},"from":[{{"sha256":"{0:064}","name":"a.patch","size":1}}]"#,
        gz.len(),
        hex(&gz),
        0
    );
    let list = |files: &[&str], more: &str| {
        let made = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        format!(r#"{{"version":"9.0.0","made":{made},"files":[{}]{more}}}"#, files.join(","))
    };
    let many: Vec<String> = (0..400).map(|i| entry(&format!("{SYSTEM}-from-{i}"), "a.patch", &gz, "")).collect();
    let mut long: Vec<&str> = many.iter().map(|it| &**it).collect();
    long.push(&raw);
    let lists = [
        ("as today", list(&[&raw], ""), false),
        ("and a gz under a new system name, after it", list(&[&raw, &packed], ""), false),
        ("and a gz under a new system name, before it", list(&[&packed, &raw], ""), false),
        ("and new fields in the entry", list(&[&entry(SYSTEM, "Nova.exe", &program, &field)], ""), false),
        ("and new fields beside the files", list(&[&raw], r#","from":"https://example.invalid/","patches":[1,{"a":null}]"#), false),
        ("NEVER: only the gz, under the old name", list(&[&entry(SYSTEM, "Nova.exe.gz", &gz, "")], ""), false),
        ("NEVER: only the gz, under the new name", list(&[&packed], ""), false),
        ("NEVER: a list of more than 64 KB", list(&long, ""), false),
        ("another version comes out in the middle", list(&[&raw], ""), true),
    ];
    for (n, (what, text, changes)) in lists.iter().enumerate() {
        let home = Home::new(Places::in_folder(folder.join(format!("it{n}"))));
        let first = folder.join(format!("first{n}"));
        fs::write(&first, "a Nova").unwrap();
        home.bring(&first, Version(0, 0, 0)).unwrap();
        let signed = signed(text.as_bytes(), &KEY);
        let (asked, brought) = (Cell::new(0), Cell::new(0));
        let get = |url: &str, part: Option<(u64, u64)>| -> Result<Reply, String> {
            asked.set(asked.get() + 1);
            let bytes: &[u8] = match url.rsplit('/').next().unwrap() {
                "latest.txt" => &signed,
                "Nova.exe" if *changes && asked.get() > 2 => &newer,
                "Nova.exe" => &program,
                "Nova.exe.gz" => &gz,
                _ => return Err("the server says 404".into()),
            };
            let bytes = part.map_or(bytes, |(a, b)| &bytes[a as usize..=b as usize]);
            brought.set(brought.get() + bytes.len());
            Ok(Reply { part: part.is_some(), body: Box::new(Cursor::new(bytes.to_vec())) })
        };
        let source = Source { from: "https://example.invalid/".into(), key: public(&KEY) };
        let came = source.look(&home, &get, &|_| ());
        let is = home.now().unwrap().ready.map(|id| fs::read(home.program(id)).unwrap());
        let ends = match (&came, is) {
            (Ok(Some(_)), Some(it)) if it == program => "UPDATES, byte for byte".into(),
            (Ok(Some(_)), Some(it)) if it == gz => "takes the packed file for the program".into(),
            (Ok(None), _) => "believes it is the newest, for ever".into(),
            (Err(no @ (No::Other | No::Endless | No::Signature | No::Garbled)), _) => format!("refuses: {no}"),
            it => format!("? {:?}", it.0),
        };
        println!("  {what}: {ends} ({} KB fetched)", brought.get() / 1000);
    }
}
