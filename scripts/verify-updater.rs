use minisign_verify::{PublicKey, Signature};
use std::{env, fs};
fn main() {
    let args: Vec<_> = env::args().collect();
    let key = PublicKey::decode(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let signature = Signature::decode(&fs::read_to_string(&args[2]).unwrap()).unwrap();
    let bytes = fs::read(&args[3]).unwrap();
    key.verify(&bytes, &signature, true).unwrap();
    let fields: Vec<_> = signature
        .trusted_comment()
        .split('\t')
        .filter_map(|field| field.strip_prefix("version:"))
        .collect();
    assert_eq!(fields, [args[4].as_str()]);
    println!(
        "Tauri updater signature and signed version verified: {}",
        args[4]
    );
}
