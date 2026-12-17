use anyhow::{Context, Result, bail};
use dove_contract::app::{AppCommand, AppEvent};
use dove_contract::run::{RunCommand, RunEvent};
use specta::Types;
use specta_typescript::Typescript;

const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bindings.ts");
const REWRITE: &str = "DOVE_WRITE_BINDINGS";

fn generated() -> Result<String> {
    let types = Types::default()
        .register::<RunCommand>()
        .register::<RunEvent>()
        .register::<AppCommand>()
        .register::<AppEvent>();
    Typescript::default()
        .header("// Generated from the dove-contract Rust types by `DOVE_WRITE_BINDINGS=1 cargo test -p dove-contract --test bindings`.")
        .export(&types, specta_serde::Format)
        .context("export the contract to TypeScript")
}

#[test]
fn bindings_match_the_rust_types() -> Result<()> {
    let fresh = generated()?;
    if std::env::var_os(REWRITE).is_some() {
        std::fs::write(BINDINGS, &fresh).context("write bindings.ts")?;
        bail!("wrote src/bindings.ts; run the test again without {REWRITE} to check it");
    }
    let committed = std::fs::read_to_string(BINDINGS).context("read src/bindings.ts")?;
    assert!(
        committed == fresh,
        "src/bindings.ts is stale; run `{REWRITE}=1 cargo test -p dove-contract --test bindings`"
    );
    Ok(())
}
