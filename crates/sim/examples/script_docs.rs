//! Writes the map script reference (`docs/scripting-reference.md`) and the editor's Lua
//! annotations (`tools/lua/canopy.lua`) from the API's spec: `just script-docs`.

mod support;

use canopy_sim::mission::spec;

const USAGE: &str = "\
script_docs   write docs/scripting-reference.md and tools/lua/canopy.lua from the API's spec

Run it in the repository's root (`just script-docs`).

Example:
  just script-docs
";

fn main() -> std::io::Result<()> {
    support::help(USAGE);
    std::fs::write("docs/scripting-reference.md", spec::reference())?;
    std::fs::create_dir_all("tools/lua")?;
    std::fs::write("tools/lua/canopy.lua", spec::annotations())?;
    println!("wrote docs/scripting-reference.md and tools/lua/canopy.lua");
    Ok(())
}
