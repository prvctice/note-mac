//! Replays browser-observed clocks/gain replies through the production native
//! control ABI. Test inputs only; no parallel envelope or lifecycle algorithm.
use note_audio_control::boundary as api;
use serde_json::{json, Value};
use std::{env, fs};
unsafe fn read(owner: *mut api::Owner, kind: u32) -> Vec<f64> {
    let ptr = api::note_audio_control_output(owner, kind);
    std::slice::from_raw_parts(ptr, api::note_audio_control_fields(kind) as usize).to_vec()
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("voice-control-replay <browser-program.json> <output.json>".into());
    }
    let program: Value = serde_json::from_slice(&fs::read(&args[0])?)?;
    let mut owners = Vec::new();
    let mut calls = Vec::new();
    unsafe {
        for row in program["constructions"].as_array().unwrap() {
            assert_eq!(
                row.as_array().unwrap().len(),
                api::note_audio_control_fields(0) as usize
            );
            let config = api::note_audio_control_config_new();
            let p = api::note_audio_control_config_data(config);
            for (i, v) in row.as_array().unwrap().iter().enumerate() {
                *p.add(i) = v.as_f64().unwrap();
            }
            let owner =
                api::note_audio_control_new(config, program["rate"].as_u64().unwrap() as u32);
            assert!(!owner.is_null());
            owners.push(owner);
        }
        for index in program["sampleAdoptions"].as_array().unwrap() {
            assert_eq!(
                api::note_audio_control_samples_ready(owners[index.as_u64().unwrap() as usize]),
                0
            );
        }
        for call in program["calls"].as_array().unwrap() {
            let owner = owners[call["voice"].as_u64().unwrap() as usize];
            let command = call["command"].as_array().unwrap();
            let operation = api::note_audio_control_begin(
                owner,
                command[0].as_u64().unwrap() as u32,
                command[1].as_f64().unwrap(),
                command[2].as_u64().unwrap() as u32,
            );
            assert!(!operation.is_null());
            let mut steps = Vec::new();
            for reply in call["replies"].as_array().unwrap() {
                let status = api::note_audio_control_advance(
                    owner,
                    operation,
                    reply[0].as_u64().unwrap() as u32,
                    reply[1].as_f64().unwrap(),
                );
                let mut row = json!({"status":status});
                if status == 1 {
                    let effect = read(owner, 1);
                    if effect[0] == 4.0 {
                        row["command"] = json!(read(owner, 2));
                    }
                    row["effect"] = json!(effect);
                }
                steps.push(row);
            }
            api::note_audio_control_operation_free(operation);
            calls.push(json!({"steps":steps,"state":read(owner,3)}));
        }
        for owner in owners {
            api::note_audio_control_free(owner);
        }
        for kind in 0..3 {
            assert_eq!(api::note_audio_control_live(kind), 0);
        }
    }
    fs::write(&args[1], serde_json::to_vec(&calls)?)?;
    Ok(())
}
