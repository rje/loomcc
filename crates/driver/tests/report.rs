//! `--report`: what is in ROM and RAM, by the names in the C.

use std::process::Command;

#[test]
fn sizes_by_name() {
    let dir = std::env::temp_dir().join(format!("loomcc-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, report) = (dir.join("game.c"), dir.join("sizes.txt"));
    let text = "const unsigned char tiles[50] = {1};\nstatic const int steps[4] = {1, 2, 3, 4};\nint grid[30];\nstatic int left;\n\
                static int once(int x) { int i; for (i = 0; i < x; i++) left += steps[i & 3] << (x & 7); return left; }\n\
                int bits(unsigned char n) { return 1 << (n & 7); }\nint twice(int x) { return once(x) + once(x + 1) + grid[x] + tiles[x]; }\n";
    std::fs::write(&file, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_loomcc"))
        .args(["-S", "-O2", "-o"])
        .arg(dir.join("game.asm"))
        .arg(format!("--report={}", report.display()))
        .arg(&file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let sizes = std::fs::read_to_string(&report).unwrap();
    let size = |name: &str| -> Option<u32> { sizes.lines().find(|l| l.split_whitespace().any(|w| w == name))?.split_whitespace().find_map(|w| w.parse().ok()) };
    assert_eq!(size("tiles"), Some(50), "{sizes}");
    assert_eq!(size("steps"), Some(8), "{sizes}");
    assert_eq!(size("grid"), Some(60), "{sizes}");
    assert_eq!(size("left"), Some(2), "{sizes}");
    assert!(size("twice").is_some_and(|n| n > 10), "{sizes}");
    assert!(sizes.contains("(table of shifts)"), "{sizes}");
    assert!(!sizes.contains("lcs"), "{sizes}");
    std::fs::remove_dir_all(&dir).unwrap();
}
