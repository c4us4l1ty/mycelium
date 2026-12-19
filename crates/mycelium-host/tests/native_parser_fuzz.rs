use wasmi::{Config, Engine, Module};
use wasmparser::Validator;

fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn wasmi_parser_acceptance_is_a_subset_of_wasmparser_under_seeded_mutation() {
    // This is a small, reproducible regression fuzzer, not a replacement for
    // long-running coverage-guided fuzzing or independent security review.
    let seeds = [
        r#"(module
            (memory (export "memory") 1)
            (func (export "mycelium_start") (result i32) (i32.const 0)))"#,
        r#"(module
            (import "env" "noop" (func $noop))
            (memory (export "memory") 1)
            (func (export "mycelium_start") (result i32)
                (call $noop)
                (i32.const 0)))"#,
        r#"(module
            (memory (export "memory") 1 2)
            (global $count (mut i32) (i32.const 0))
            (func (export "mycelium_start") (result i32)
                (local $value i32)
                (local.get $value)
                (if (result i32)
                    (then (i32.const 1))
                    (else (i32.const 0)))
                (global.set $count)
                (i32.const 0)))"#,
        r#"(module
            (memory (export "memory") 1)
            (data (i32.const 4) "seed-data")
            (func (export "mycelium_start") (result i32)
                (i32.const 0)))"#,
    ];
    let valid_modules: Vec<Vec<u8>> = seeds
        .iter()
        .map(|source| wat::parse_str(source).expect("valid Wasm seed module"))
        .collect();
    for seed in &valid_modules {
        Validator::new()
            .validate_all(seed)
            .expect("fuzz seed must pass wasmparser validation");
    }

    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);

    for initial_state in [0x1592_5996, 0x1111_1111, 0x0123_4567, 0xdead_beef] {
        let mut state = initial_state;
        for case_index in 0..512 {
            let mut bytes =
                valid_modules[(next_random(&mut state) as usize) % valid_modules.len()].clone();
            let mutation_count = (next_random(&mut state) % 4 + 1) as usize;
            for _ in 0..mutation_count {
                let choice = next_random(&mut state) % 4;
                match choice {
                    0 if !bytes.is_empty() => {
                        let index = next_random(&mut state) as usize % bytes.len();
                        bytes[index] ^= next_random(&mut state) as u8;
                    }
                    1 => {
                        let index = next_random(&mut state) as usize % (bytes.len() + 1);
                        bytes.insert(index, next_random(&mut state) as u8);
                    }
                    2 if !bytes.is_empty() => {
                        let index = next_random(&mut state) as usize % bytes.len();
                        bytes.remove(index);
                    }
                    _ => bytes.push(next_random(&mut state) as u8),
                }
            }

            let wasmparser_accepts = Validator::new().validate_all(&bytes).is_ok();
            let wasmi_accepts = Module::new(&engine, &bytes[..]).is_ok();
            assert!(
                !wasmi_accepts || wasmparser_accepts,
                "Wasmi accepted bytes rejected by wasmparser: seed={initial_state:#x}, case={case_index}, len={}",
                bytes.len()
            );
        }
    }
}
