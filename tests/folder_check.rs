//! What folder_path makes of real metadata: `META_DIR=dir META_ID=id cargo test --test folder_check -- --ignored --nocapture`
#[test]
#[ignore]
fn folder_of_a_real_document() {
    let (Ok(dir), Ok(id)) = (std::env::var("META_DIR"), std::env::var("META_ID")) else { return };
    println!("folder: {:?}", ghostwriter::memory::folder_path(std::path::Path::new(&dir), &id));
}
