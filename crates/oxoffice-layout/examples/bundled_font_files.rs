//! Prints the bundled fonts as JSON, `(family, file)` in the order the font database is built in: what the
//! JavaScript package's smoke test (`scripts/js_package_smoke.py`) holds the package's font manifest to, from the
//! native side's own table.

fn main() {
    let fonts: Vec<String> = oxoffice_layout::bundled_fonts::BUNDLED_FONT_FILES
        .iter()
        .map(|(family, file)| format!("{{\"family\": \"{family}\", \"file\": \"{file}\"}}"))
        .collect();
    println!("{{\"fonts\": [{}]}}", fonts.join(", "));
}
