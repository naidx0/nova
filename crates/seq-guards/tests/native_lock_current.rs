use super::desktop::read;
#[test]
fn desktop_lock_matches_its_manifest() {
    let package = read("desktop/package.json");
    let lock = read("desktop/package-lock.json");
    let root = lock.split("\"node_modules/").next().unwrap();
    let mut count = 0;
    for line in package.lines().filter(|l| l.contains(": \"^")) {
        let dep = line.trim().trim_end_matches(',');
        assert!(root.contains(dep), "missing {dep}");
        count += 1;
    }
    assert!(count > 10 && lock.contains("node_modules/electron"));
}
