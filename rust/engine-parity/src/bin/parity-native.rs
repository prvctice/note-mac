//! The native side of the parity probe (docs/web/ENGINE-PARITY.md).
//!
//! `parity-native`: `render_hashes`' 152 lines (they must equal its output).
//! `parity-native dump <dir>`: also writes each render's samples to
//! `<dir>/<line number>.f32` (left then right, f32 little endian).
//! `parity-native wide [<dir>]`: those and `wide_cases` (case 153 on), with
//! `dump`'s files when a directory is given.
//! `parity-native variants <case numbers...>`: each case's bisect steps
//! (`note_engine_parity::variant`), one line per step: `<case> <step> <line>`.
//! `parity-native line <case numbers...>`: those cases' lines, `<case> <line>`.
//! `parity-native spec <case> <spec>...`: the case changed by each spec
//! (`note_engine_parity::variant_spec`), one line each: `<case> <spec> <line>`.
//! `parity-native math <dir>`: the math probe's outputs, `<dir>/<function>.u64`.
//! `parity-native case <number> <step> <file>`: one render's samples.
use note_engine_parity::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wide = args.first().is_some_and(|a| a == "wide");
    let cases = all_cases();
    let count = if wide { cases.len() } else { 152 };
    match args.first().map(String::as_str) {
        None | Some("dump") | Some("wide") => {
            let dir = args.get(1);
            for (i, case) in cases.iter().enumerate().take(count) {
                let result = render_case(case, &case.json);
                if let (Some(dir), Ok((l, r))) = (dir, &result) {
                    let bytes: Vec<u8> = l.iter().chain(r).flat_map(|s| s.to_le_bytes()).collect();
                    std::fs::write(format!("{dir}/{:03}.f32", i + 1), bytes).unwrap();
                }
                println!("{}", line(&case.name, &result));
            }
        }
        Some("variants") => {
            for number in &args[1..] {
                let i: usize = number.parse().unwrap();
                let case = &cases[i - 1];
                for step in 0..VARIANTS {
                    let json = if step == 0 {
                        case.json.clone()
                    } else {
                        variant(&case.json, step).unwrap()
                    };
                    println!("{i} {step} {}", line(&case.name, &render_case(case, &json)));
                }
            }
        }
        Some("case") => {
            let i: usize = args[1].parse().unwrap();
            let step: usize = args[2].parse().unwrap();
            let case = &cases[i - 1];
            let json = if step == 0 {
                case.json.clone()
            } else {
                variant(&case.json, step).unwrap()
            };
            let (l, r) = render_case(case, &json).unwrap();
            let bytes: Vec<u8> = l.iter().chain(&r).flat_map(|s| s.to_le_bytes()).collect();
            std::fs::write(&args[3], bytes).unwrap();
        }
        Some("line") => {
            for number in &args[1..] {
                let i: usize = number.parse().unwrap();
                let case = &cases[i - 1];
                println!("{i} {}", line(&case.name, &render_case(case, &case.json)));
            }
        }
        Some("spec") => {
            // spec <case> <spec>...: one line per spec.
            let i: usize = args[1].parse().unwrap();
            let case = &cases[i - 1];
            for spec in &args[2..] {
                let result = variant_spec(&case.json, spec)
                    .ok_or_else(|| "spec does not apply".to_owned())
                    .and_then(|json| render_case(case, &json));
                println!("{i} {spec} {}", line(&case.name, &result));
            }
        }
        Some("math") => {
            for (i, name) in MATH.iter().enumerate() {
                let bytes: Vec<u8> = math(i).into_iter().flat_map(u64::to_le_bytes).collect();
                std::fs::write(format!("{}/{name}.u64", args[1]), bytes).unwrap();
            }
        }
        Some(other) => panic!("unknown mode {other}"),
    }
}
