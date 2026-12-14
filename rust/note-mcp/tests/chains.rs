//! Saved rack chains through the server: the shipped list and catalog, one
//! chain's units, a library chain written and listed, refusals.
mod common;
use common::Server;
use serde_json::json;

#[test]
fn chains_list_get_and_put() {
    let mut s = Server::ready("chains", &[]);
    let l = s.ok("list_chains", json!({}));
    let names: Vec<&str> = l["chains"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Phased seventies") && names.contains(&"Master: clean and loud"), "{names:?}");
    assert_eq!(l["catalog"]["groups"].as_array().unwrap().len(), 4);
    assert_eq!(l["catalog"]["maxUnits"], 8);
    let g = s.ok("get_chain", json!({"id": "worn-cassette"}));
    assert_eq!(g["chain"]["format"], "note.chain/1");
    let tape = g["chain"]["units"].as_array().unwrap().iter().find(|u| u["type"] == "tape").unwrap();
    assert_eq!(tape["hiss_db"], -120.0, "no hiss");
    // A chain of the owner's: written, listed, read back.
    let chain = json!({"format": "note.chain/1", "id": "late-night", "name": "Late night",
        "units": [{"type": "phaser", "rate": 0.3}, {"type": "plate", "mix": 0.3, "on": false}]});
    let p = s.ok("put_chain", json!({"chain": chain}));
    assert!(p["path"].as_str().unwrap().ends_with("chains/late-night.json"));
    let l = s.ok("list_chains", json!({}));
    let mine = l["chains"].as_array().unwrap().iter().find(|c| c["id"] == "late-night").unwrap();
    assert_eq!(mine["origin"], "library");
    assert_eq!(mine["units"][1]["on"], false);
    // Refusals: an expression, a shipped id.
    let e = s.fails("put_chain", json!({"chain": {"format": "note.chain/1", "id": "x", "name": "X", "units": [{"type": "phaser", "rate": "0.2 + x"}]}}));
    assert!(e["message"].as_str().unwrap().contains("plain numbers"), "{e}");
    let e = s.fails("put_chain", json!({"chain": {"format": "note.chain/1", "id": "phased-seventies", "name": "X", "units": []}}));
    assert!(e["message"].as_str().unwrap().contains("shipped"), "{e}");
    s.close();
}
