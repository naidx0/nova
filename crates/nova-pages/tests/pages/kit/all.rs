/// The example pages of the kit, by name, and what the file of one says.
pub const EXAMPLES: [(&str, &str, Option<&str>); 12] = [
    ("board", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/board.html")), None),
    ("comparison", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/comparison.html")), None),
    ("report", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/report.html")), None),
    ("tool", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/tool.html")), None),
    ("chart", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/chart.html")), None),
    ("table", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/table.html")), None),
    ("plain", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/plain.html")), None),
    ("plan", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/plan.html")), None),
    ("status", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/status.html")), None),
    ("settings", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/settings.html")), None),
    ("question", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/question.html")), None),
    ("watch", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/watch.html")), Some(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/kit/watch.json")))),
];
