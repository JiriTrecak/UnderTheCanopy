//! Whatever maps the repository ships pass the package check of `canopy check`: they follow
//! the content's rules, start a match, give every start room and flat dry ground, leave
//! lanes wide enough for armies to every start, camp and amber site, name only known text,
//! and pass the mission check when they have a script. No test here names a shipped map.

use crate::shipped;

#[test]
fn shipped_maps_pass_the_package_check() {
    shipped::each(|shipped| {
        let checked =
            canopy_sim::package_check::map(&shipped.content, &shipped.map, &shipped.file.file);
        assert!(
            checked.problems.is_empty(),
            "{}:\n{}",
            shipped.file.file,
            checked.problems.join("\n")
        );
    });
}
