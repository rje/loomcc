//! `-g`: the labels say where code comes from and change nothing else.

use std::path::{Path, PathBuf};
use std::process::Command;

fn compile(file: &Path, options: &[&str]) -> String {
    let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/harness/include");
    let out = Command::new(env!("CARGO_BIN_EXE_loomcc")).args(["-S", "-w", "-I"]).arg(include).args(options).arg(file).output().unwrap();
    assert!(out.status.success(), "{}: {}", file.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn is_place(line: &str) -> bool {
    line.starts_with("lcs") && line.contains("_at_") && line.ends_with(':')
}

fn tests_of(dir: &str) -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/tests").join(dir);
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "c")).collect();
    v.sort();
    v
}

#[test]
fn the_code_stays_the_same() {
    let files: Vec<_> = ["t4-exec/simplify", "t4-exec/reuse", "t4-exec/arith32"].into_iter().flat_map(tests_of).collect();
    assert!(files.len() > 8);
    for file in files {
        for level in ["-O0", "-O2"] {
            let (plain, marked) = (compile(&file, &[level]), compile(&file, &[level, "-g"]));
            assert!(!plain.lines().any(is_place));
            assert!(marked.lines().any(is_place), "{} has no places", file.display());
            assert!(plain.lines().eq(marked.lines().filter(|l| !is_place(l))), "{} {level}: other code with -g", file.display());
        }
    }
}

#[test]
fn every_line_with_code_is_marked() {
    let dir = std::env::temp_dir().join(format!("loomcc-places-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("my-game.c");
    let text = "int g; void h(int);\nvoid f(int x, int y)\n{\n    if (x < -5 || x > 9 || y < 3)\n        return;\n    g = x;\n    while (y--) {\n        if (x & 1)\n            h(x + y);\n        x >>= 1;\n    }\n}\n";
    std::fs::write(&file, text).unwrap();
    for level in ["-O0", "-O2"] {
        let code = compile(&file, &["-g", level]);
        for line in [4, 5, 6, 7, 8, 9, 10] {
            assert!(code.contains(&format!("_at_my_game_c_{line}_")), "{level}: line {line} is not marked:\n{code}");
        }
        // The call is under its line's label.
        let place = code.lines().take_while(|l| !l.contains("jsl h")).filter(|l| is_place(l)).last().unwrap();
        assert!(place.contains("_c_9_"), "{level}: {place}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
