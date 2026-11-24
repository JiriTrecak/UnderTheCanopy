//! Every resource a presentation plays must be a runtime file of an asset: the icon image
//! and the textures and models of each enabled layer of its bound effects.

use super::Presentation;

use crate::{
    Content,
    assets::FileRole,
    effects::{Effect, Layer},
    error::Error,
};
use std::collections::BTreeSet;

/// A runtime file of an asset, by role and one-based index: an image, a sound or a model.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ResourceRef<'a> {
    pub asset: &'a str,
    pub role: FileRole,
    pub index: u32,
}

/// Checks that every resource each ability's presentation plays is a runtime file of an
/// asset.
pub(crate) fn check_resources(content: &Content, errors: &mut Vec<Error>) {
    for ability in &content.abilities.abilities {
        let at = ability.id.as_str();
        let file = content.files.get(at).map_or("abilities", String::as_str);
        let presentation = &ability.presentation;
        let refs = match presentation_resources(presentation, &content.effects) {
            Ok(refs) => refs,
            Err(unknown) => {
                errors.push(Error::new(
                    file,
                    at,
                    format!("Unknown visual effect {unknown}"),
                ));
                continue;
            }
        };
        for resource in refs.into_iter().collect::<BTreeSet<_>>() {
            let found = content
                .asset_file(resource.asset, resource.role, resource.index)
                .is_some();
            if !found {
                errors.push(Error::new(
                    file,
                    at,
                    format!(
                        "Missing published effect {role} {asset}/{role}:{index}",
                        role = resource.role.name(),
                        asset = resource.asset,
                        index = resource.index
                    ),
                ));
            }
        }
    }
}

/// The icon and every resource of the enabled layers of the bound effects, or the first
/// unknown effect id.
pub(crate) fn presentation_resources<'a>(
    presentation: &'a Presentation,
    effects: &'a [Effect],
) -> Result<Vec<ResourceRef<'a>>, &'a str> {
    let mut refs: Vec<ResourceRef> = presentation
        .icon
        .iter()
        .map(|icon| ResourceRef {
            asset: icon.as_str(),
            role: FileRole::Image,
            index: 1,
        })
        .collect();
    for binding in &presentation.effects {
        let effect = effects
            .iter()
            .find(|e| e.id == binding.effect)
            .ok_or(binding.effect.as_str())?;
        for layer in effect.layers.iter().filter(|l| l.enabled) {
            refs.extend(layer_resources(layer));
        }
    }
    Ok(refs)
}

fn layer_resources(layer: &Layer) -> impl Iterator<Item = ResourceRef<'_>> {
    let textures = layer.textures().map(|asset| ResourceRef {
        asset,
        role: FileRole::Image,
        index: 1,
    });
    let models = layer.models().map(|(asset, index)| ResourceRef {
        asset,
        role: FileRole::Geometry,
        index,
    });
    textures.chain(models)
}
