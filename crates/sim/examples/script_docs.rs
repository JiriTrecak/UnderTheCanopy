//! Writes the map script reference (`docs/scripting-reference.md`), the editor's Lua
//! annotations (`tools/lua/canopy.lua`) from the API's spec, and the content field
//! reference (`docs/content-reference.md`) from the content schemas: `just script-docs`.

mod support;

use canopy_sim::mission::spec;

const USAGE: &str = "\
script_docs   write docs/scripting-reference.md and tools/lua/canopy.lua from the API's spec,
              and docs/content-reference.md from the content schemas

Run it in the repository's root (`just script-docs`).

Example:
  just script-docs
";

fn main() -> std::io::Result<()> {
    support::help(USAGE);
    std::fs::write("docs/scripting-reference.md", spec::reference())?;
    std::fs::create_dir_all("tools/lua")?;
    std::fs::write("tools/lua/canopy.lua", spec::annotations())?;
    std::fs::write(
        "docs/content-reference.md",
        canopy_content::schema::reference(),
    )?;
    println!(
        "wrote docs/scripting-reference.md, tools/lua/canopy.lua and docs/content-reference.md"
    );
    Ok(())
}
