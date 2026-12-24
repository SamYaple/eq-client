//! Share prepared static images between the preview and its admitted scene.
use super::{BC_TEXTURES, BuiltTextures, repeat_sampler, zone_textures};
use bevy::{
    asset::RenderAssetUsages,
    prelude::Image,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use eq_client_assets::{
    BlockFormat, ZoneAsset, ZoneLayout,
    prepared::{self, Texture, Textures},
};
use std::{
    fs::File,
    path::Path,
    sync::{Arc, atomic::Ordering},
};

#[cfg(test)]
mod tests;

/// Identity of the selected static scene inputs. Loose files disable reuse.
/// Refresh lighting independently on reuse. Change the domain string when
/// image processing, material masking, pack resolution or mip rules change.
#[must_use]
pub fn zone_cache_key(
    directory: &Path,
    name: &str,
    layout: ZoneLayout,
    ids: &[String],
) -> Option<[u8; 32]> {
    let mut hash = blake3::Hasher::new();
    hash.update(b"MA zone textures v1");
    hash.update(&[u8::from(BC_TEXTURES.load(Ordering::Relaxed))]);
    for id in ids {
        hash.update(b"pack");
        hash.update(blake3::hash(id.as_bytes()).as_bytes());
    }
    let (effective, paths) = prepared::sources(directory, name, layout, ids)?;
    hash.update(&[u8::from(effective == ZoneLayout::Revamped)]);
    for path in paths {
        hash.update(b"archive");
        hash.update(blake3::hash(path.as_os_str().as_encoded_bytes()).as_bytes());
        let file = File::open(&path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut content = blake3::Hasher::new();
        content.update_reader(file).ok()?;
        hash.update(content.finalize().as_bytes());
    }
    Some(*hash.finalize().as_bytes())
}

/// Size of the shared texture bytes retained with a prepared zone.
#[must_use]
pub fn prepared_texture_bytes(zone: &ZoneAsset) -> usize {
    zone.prepared_textures
        .images
        .iter()
        .map(|t| t.opaque.len() + t.masked.as_ref().map_or(0, Vec::len))
        .sum()
}

pub(crate) fn prepare_zone_images(zone: &mut ZoneAsset) {
    let names: Vec<_> = zone.textures.iter().map(|t| t.name.clone()).collect();
    let built = zone_textures::build(zone);
    zone.prepared_textures.images = Arc::new(
        names
            .into_iter()
            .zip(built.0)
            .map(|(name, (opaque, masked))| {
                let descriptor = &opaque.texture_descriptor;
                Texture {
                    name,
                    width: descriptor.size.width,
                    height: descriptor.size.height,
                    blocks: match descriptor.format {
                        TextureFormat::Bc1RgbaUnormSrgb => Some(BlockFormat::Bc1),
                        TextureFormat::Bc2RgbaUnormSrgb => Some(BlockFormat::Bc2),
                        TextureFormat::Bc3RgbaUnormSrgb => Some(BlockFormat::Bc3),
                        _ => None,
                    },
                    opaque: opaque.data.expect("built zone image has pixels"),
                    masked: masked.and_then(|m| m.data),
                }
            })
            .collect(),
    );
}

pub(super) fn built(table: Textures) -> BuiltTextures {
    BuiltTextures(
        Arc::unwrap_or_clone(table.images)
            .into_iter()
            .map(|texture| {
                let image = |data, blocks| {
                    let format = match blocks {
                        Some(BlockFormat::Bc1) => TextureFormat::Bc1RgbaUnormSrgb,
                        Some(BlockFormat::Bc2) => TextureFormat::Bc2RgbaUnormSrgb,
                        Some(BlockFormat::Bc3) => TextureFormat::Bc3RgbaUnormSrgb,
                        None => TextureFormat::Rgba8UnormSrgb,
                    };
                    let mut image = Image::new_uninit(
                        Extent3d {
                            width: texture.width,
                            height: texture.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        format,
                        RenderAssetUsages::RENDER_WORLD,
                    );
                    image.data = Some(data);
                    image.texture_descriptor.label = Some("zone texture");
                    image.texture_descriptor.mip_level_count =
                        texture.width.max(texture.height).ilog2() + 1;
                    image.sampler = repeat_sampler();
                    image
                };
                (
                    image(texture.opaque, texture.blocks),
                    texture.masked.map(|data| image(data, None)),
                )
            })
            .collect(),
    )
}
