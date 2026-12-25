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

/// The ROM's symbol file maps each instruction to a line, for debuggers.
#[test]
fn a_debugger_finds_the_lines() {
    let dir = std::env::temp_dir().join(format!("loomcc-lines-{}", std::process::id()));
    for d in ["src/enemies", "src/player", "out"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    // Two files with the same name, and a function that disappears into another.
    std::fs::write(dir.join("src/enemies/tick.c"), "#include \"../step.h\"\nint e;\nvoid enemies(void)\n{\n    e = step(e);\n}\n").unwrap();
    std::fs::write(
        dir.join("src/player/tick.c"),
        "#include \"../step.h\"\nint p;\nvoid enemies(void);\nint main(void)\n{\n    p = step(3);\n\n\n    enemies();\n    return 0;\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/step.h"), "static int step(int x)\n{\n    return x * 3;\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_loomcc"))
        .current_dir(&dir)
        .args(["--standalone", "-g", "src/enemies/tick.c", "src/player/tick.c", "-o", "out/game.sfc"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = std::fs::read_to_string(dir.join("out/game.sym")).unwrap();
    let rom = std::fs::read(dir.join("out/game.sfc")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let part = |name: &str| text.split(&format!("[{name}]\n")).nth(1).unwrap().lines().take_while(|l| !l.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let files: Vec<(String, String)> = part("source files v2").iter().map(|l| (l[5..9].to_string(), l[19..].to_string())).collect();
    let number = |name: &str| files.iter().find(|f| f.1 == name).unwrap_or_else(|| panic!("{name} is not in {files:?}")).0.clone();
    let (enemies, player, step) = (number("../src/enemies/tick.c"), number("../src/player/tick.c"), number("../src/step.h"));
    let lines = part("addr-to-line mapping v2");
    let at = |file: &str, line: u32| lines.iter().filter(|l| l.ends_with(&format!(":{file}:{line:08x}"))).collect::<Vec<_>>();
    for (file, line) in [(&enemies, 5), (&player, 6), (&player, 10), (&step, 3)] {
        assert!(!at(file, line).is_empty(), "line {line} of file {file} has no code:\n{}", lines.join("\n"));
    }
    // The first column is a place in the ROM, the third an address: here is the store to `p`.
    let store = at(&player, 6).into_iter().map(|l| usize::from_str_radix(&l[..8], 16).unwrap()).find(|a| rom[*a] == 0x8d).unwrap();
    let labels = part("labels");
    let p = labels.iter().find(|l| l.ends_with(" p")).unwrap();
    assert_eq!(format!("{:02x}{:02x}", rom[store + 2], rom[store + 1]), p[3..7]);
    assert!(at(&player, 6).iter().all(|l| l[9..11] == *"80" && l[12..16] == l[4..8] && u32::from_str_radix(&l[17..21], 16).unwrap() >= 0x8000));
}
