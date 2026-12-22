//! Refuse unread geometry instead of returning a partial ordinary world.
use crate::Archive;
use std::collections::BTreeSet;

use glam::{Quat, Vec3};
use libeq_eqg::{
    mesh::{Mesh, MeshKind},
    zone,
};

use super::super::{render, unreadable};
use crate::{LoadError, ZoneObject};

pub(super) fn files(archive: &mut Archive, zone: &str) -> Result<Vec<String>, LoadError> {
    let mut names = BTreeSet::new();
    for file in archive.filenames()? {
        let file = file.to_ascii_lowercase();
        let Some((stem, extension)) = file.rsplit_once('.') else {
            return Err(unreadable(zone, &"unsupported EQG zone archive member"));
        };
        // A mesh's name becomes an actor's. Any other member is only ever
        // asked for by the name some record gives, and Lavastorm's pictures
        // have spaces in theirs.
        let allowed = match extension {
            "mod" | "ter" => stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "zon" | "dds" | "lit" | "bat" | "fx" => true,
            _ => false,
        };
        if stem.is_empty() || !allowed || !names.insert(file) {
            return Err(unreadable(
                zone,
                &"unsupported or ambiguous EQG zone archive member",
            ));
        }
    }
    Ok(names.into_iter().collect())
}

pub(super) fn mesh_name(bytes: &[u8], zone: &str) -> Result<String, LoadError> {
    let name = std::str::from_utf8(bytes)
        .map_err(|_| unreadable(zone, &"non-text model name"))?
        .to_ascii_lowercase();
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return Err(unreadable(zone, &"model name requires its exact extension"));
    };
    if stem.is_empty()
        || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !matches!(extension, "mod" | "ter")
    {
        return Err(unreadable(zone, &"unsupported model name"));
    }
    Ok(name)
}

pub(super) fn mesh(mesh: &Mesh<'_>, zone: &str) -> Result<(Vec3, Vec3), LoadError> {
    if !matches!(mesh.version, 1..=3)
        || !mesh.trailing_data.is_empty()
        || (mesh.version == 2 && mesh.uv_marker != Some(1))
        || (mesh.kind == MeshKind::Model && mesh.bone_count != Some(0))
        || mesh.vertices.is_empty()
        || mesh.triangles.is_empty()
    {
        return Err(unreadable(
            zone,
            &"unsupported EQG zone mesh version, skeleton or suffix",
        ));
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for vertex in &mesh.vertices {
        if !vertex
            .position
            .iter()
            .chain(&vertex.normal)
            .chain(&vertex.uv0)
            .chain(vertex.uv1.iter().flatten())
            .all(|v| v.is_finite())
        {
            return Err(unreadable(zone, &"non-finite EQG zone vertex"));
        }
        let point = Vec3::from_array(render(vertex.position));
        min = min.min(point);
        max = max.max(point);
    }
    for triangle in &mesh.triangles {
        let points = triangle.vertex_indices.map(|index| {
            Vec3::from_array(
                mesh.vertices[usize::try_from(index).expect("reader bounded the index")].position,
            )
        });
        let cross = (points[1] - points[0]).cross(points[2] - points[0]);
        if !cross.is_finite() || !cross.length_squared().is_finite() {
            return Err(unreadable(zone, &"unrepresentable EQG zone face plane"));
        }
        // Native stores the low sixteen flag bits. Only ordinary/passable
        // faces are supported here; upper authored bits are not new modes.
        if triangle.flags & 0xfffe != 0
            || (triangle.material_index != u32::MAX
                && !usize::try_from(triangle.material_index)
                    .is_ok_and(|index| index < mesh.materials.len()))
        {
            return Err(unreadable(
                zone,
                &"unsupported EQG zone face flags or material",
            ));
        }
    }
    if !bounds_representable(min, max) {
        return Err(unreadable(zone, &"unrepresentable EQG zone bounds"));
    }
    Ok((min, max))
}

pub(super) fn placement(placement: &zone::Placement<'_>, name: &str) -> Result<(), LoadError> {
    if !placement
        .position
        .iter()
        .chain(&placement.rotation)
        .all(|v| v.is_finite())
        || !placement.scale.is_finite()
        || placement.scale <= 0.0
        || !placement.scale.recip().is_finite()
        || !(placement.scale * placement.scale).is_finite()
    {
        return Err(unreadable(
            name,
            &"unsupported or non-finite EQG zone placement",
        ));
    }
    Ok(())
}

pub(super) fn placed_bounds(
    object: &ZoneObject,
    bounds: (Vec3, Vec3),
    zone: &str,
) -> Result<(), LoadError> {
    let transform = glam::Mat4::from_scale_rotation_translation(
        Vec3::from_array(object.scale),
        Quat::from_array(object.rotation),
        Vec3::from_array(object.translation),
    );
    if !transform.is_finite() || !transform.inverse().is_finite() {
        return Err(unreadable(
            zone,
            &"unrepresentable EQG zone placement matrix",
        ));
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for x in [bounds.0.x, bounds.1.x] {
        for y in [bounds.0.y, bounds.1.y] {
            for z in [bounds.0.z, bounds.1.z] {
                let point = transform.transform_point3(Vec3::new(x, y, z));
                if !point.is_finite() {
                    return Err(unreadable(
                        zone,
                        &"unrepresentable placed EQG zone geometry",
                    ));
                }
                min = min.min(point);
                max = max.max(point);
            }
        }
    }
    if !bounds_representable(min, max) {
        return Err(unreadable(zone, &"unrepresentable placed EQG zone bounds"));
    }
    Ok(())
}

fn bounds_representable(min: Vec3, max: Vec3) -> bool {
    // Keep both the center and a conservative squared face-area bound usable
    // by the existing f32 collision consumers; do not clamp authored geometry.
    let squared = (max - min).length_squared();
    (min + max).is_finite() && squared.is_finite() && (squared * squared).is_finite()
}
