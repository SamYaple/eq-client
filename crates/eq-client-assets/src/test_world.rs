//! Builds S3D archives and the WLD files inside them byte by byte for tests,
//! laid out as the formats lay them out, so no test needs game files.
//! Other crates' tests reach a few of them through [`crate::testing`].
#![cfg_attr(not(test), allow(dead_code))]

use std::io::Cursor;
use std::path::Path;

use libeq::pfs::PfsWriter;

/// The header version of old-format WLD files.
pub(crate) const OLD_FORMAT: u32 = 0x0001_5500;
/// The header version of new-format WLD files, whose mesh texture coordinates
/// are 32-bit floats.
pub(crate) const NEW_FORMAT: u32 = 0x1000_C800;

/// The key that WLD string hashes are encoded with, by XOR.
const STRING_KEY: [u8; 8] = [0x95, 0x3a, 0xc5, 0x2a, 0x95, 0x7a, 0x95, 0x6a];

pub(crate) struct WorldFile {
    version: u32,
    strings: Vec<u8>,
    /// How many strings the hash holds, the empty first one included.
    string_count: usize,
    fragments: Vec<(u32, Vec<u8>)>,
}

impl WorldFile {
    pub(crate) fn new(version: u32) -> Self {
        Self {
            version,
            strings: vec![0],
            string_count: 1,
            fragments: Vec::new(),
        }
    }

    /// Adds a name to the string hash and returns its (negative) reference.
    pub(crate) fn name(&mut self, name: &str) -> i32 {
        let reference = -i32::try_from(self.strings.len()).unwrap();
        self.strings.extend(name.as_bytes());
        self.strings.push(0);
        self.string_count += 1;
        reference
    }

    /// Adds a fragment, padded to 4 bytes, and returns its 1-based index.
    pub(crate) fn fragment(&mut self, fragment_type: u32, mut body: Vec<u8>) -> i32 {
        body.resize(body.len().div_ceil(4) * 4, 0);
        self.fragments.push((fragment_type, body));
        i32::try_from(self.fragments.len()).unwrap()
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut strings: Vec<u8> = self
            .strings
            .iter()
            .zip(STRING_KEY.iter().cycle())
            .map(|(byte, key)| byte ^ key)
            .collect();
        strings.resize(strings.len().div_ceil(4) * 4, 0);
        let count = |n: usize| u32::try_from(n).unwrap();
        let largest = self.fragments.iter().map(|f| f.1.len()).max().unwrap_or(0);
        let header = [
            0x5450_3D02,
            self.version,
            count(self.fragments.len()),
            0,
            count(largest),
            count(strings.len()),
            count(self.string_count),
        ];
        let mut out: Vec<u8> = header.iter().flat_map(|word| word.to_le_bytes()).collect();
        out.extend(strings);
        for (fragment_type, body) in &self.fragments {
            out.extend(count(body.len()).to_le_bytes());
            out.extend(fragment_type.to_le_bytes());
            out.extend(body);
        }
        out.extend([0xff; 4]);
        out
    }
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// A 0x30 material with no texture and the given render method.
pub(crate) fn material(name: i32, render_method: u32) -> Vec<u8> {
    material_with_flags(name, render_method, 0)
}

/// A material whose authored flags are independent of its render method.
pub(crate) fn material_with_flags(name: i32, render_method: u32, flags: u32) -> Vec<u8> {
    let mut body = words(&[name.cast_unsigned(), flags, render_method, 0]);
    body.extend(1.0_f32.to_le_bytes());
    body.extend(1.0_f32.to_le_bytes());
    body.extend(0_u32.to_le_bytes());
    if flags & 0x02 != 0 {
        body.extend(0_u32.to_le_bytes());
        body.extend(0.0_f32.to_le_bytes());
    }
    body
}

/// A 0x31 palette of one material.
pub(crate) fn palette(name: i32, material: i32) -> Vec<u8> {
    words(&[name.cast_unsigned(), 0, 1, material.cast_unsigned()])
}

/// Texture coordinates as one of the two WLD formats stores them.
pub(crate) enum Coordinates {
    Old([(i16, i16); 3]),
    New([(f32, f32); 3]),
}

/// A 0x36 mesh of one triangle whose one face group claims `grouped_faces`
/// faces of material 0 in `palette`.
pub(crate) fn triangle(
    name: i32,
    palette: i32,
    coordinates: &Coordinates,
    grouped_faces: u16,
) -> Vec<u8> {
    skinned_triangle(name, palette, coordinates, grouped_faces, &[])
}

/// A triangle as [`triangle`] makes it, whose vertices belong to bones in
/// `skin` runs of (vertex count, bone).
pub(crate) fn skinned_triangle(
    name: i32,
    palette: i32,
    coordinates: &Coordinates,
    grouped_faces: u16,
    skin: &[(u16, u16)],
) -> Vec<u8> {
    triangle_of(
        name,
        palette,
        coordinates,
        grouped_faces,
        skin,
        &[],
        (0x0001_8003, 0),
    )
}

/// [`skinned_triangle`] with the mesh's own 0x36 flags and its one face's
/// flags, such as 0x10 for a face the player passes through.
pub(crate) fn flagged_triangle(
    name: i32,
    palette: i32,
    coordinates: &Coordinates,
    grouped_faces: u16,
    skin: &[(u16, u16)],
    flags: (u32, u16),
) -> Vec<u8> {
    triangle_of(name, palette, coordinates, grouped_faces, skin, &[], flags)
}

/// A one-triangle 0x36 mesh whose vertices carry these colours (none, or
/// one each).
pub(crate) fn coloured_triangle(
    name: i32,
    palette: i32,
    coordinates: &Coordinates,
    colours: &[u32],
) -> Vec<u8> {
    triangle_of(
        name,
        palette,
        coordinates,
        1,
        &[],
        colours,
        (0x0001_8003, 0),
    )
}

fn triangle_of(
    name: i32,
    palette: i32,
    coordinates: &Coordinates,
    grouped_faces: u16,
    skin: &[(u16, u16)],
    colours: &[u32],
    (mesh_flags, face_flags): (u32, u16),
) -> Vec<u8> {
    let mut body = words(&[name.cast_unsigned(), mesh_flags, palette.cast_unsigned()]);
    // Animation, two unknown references, center, three unknowns, radius,
    // minimum and maximum.
    body.extend([0_u8; 12 + 12 + 12 + 4 + 24]);
    // Positions, coordinates, normals, colors, faces, skin groups, face
    // groups, vertex groups, mesh operations and scale.
    let skin_count = u16::try_from(skin.len()).unwrap();
    let colour_count = u16::try_from(colours.len()).unwrap();
    for count in [3_u16, 3, 3, colour_count, 1, skin_count, 1, 1, 0, 0] {
        body.extend(count.to_le_bytes());
    }
    for axis in [0_i16, 0, 0, 1, 0, 0, 0, 1, 0] {
        body.extend(axis.to_le_bytes());
    }
    match coordinates {
        Coordinates::Old(pairs) => {
            for (u, v) in pairs {
                body.extend(u.to_le_bytes());
                body.extend(v.to_le_bytes());
            }
        }
        Coordinates::New(pairs) => {
            for (u, v) in pairs {
                body.extend(u.to_le_bytes());
                body.extend(v.to_le_bytes());
            }
        }
    }
    body.extend([0_u8, 0, 127].repeat(3));
    body.extend(words(colours));
    // The face (flags, then its vertices), the skin runs, its face group
    // and vertex group.
    for word in [face_flags, 0, 1, 2] {
        body.extend(word.to_le_bytes());
    }
    for (count, bone) in skin {
        body.extend(count.to_le_bytes());
        body.extend(bone.to_le_bytes());
    }
    for word in [grouped_faces, 0, 3, 0] {
        body.extend(word.to_le_bytes());
    }
    body
}

/// A 0x31 palette of these materials, in order.
pub(crate) fn palette_of(name: i32, materials: &[i32]) -> Vec<u8> {
    let mut body = words(&[
        name.cast_unsigned(),
        0,
        u32::try_from(materials.len()).unwrap(),
    ]);
    for material in materials {
        body.extend(material.cast_unsigned().to_le_bytes());
    }
    body
}

/// A 0x36 mesh of these vertices and faces, its faces grouped by material
/// in `groups` runs of (face count, material index), its vertices on bones
/// in `skin` runs of (vertex count, bone); texture coordinates zero.
pub(crate) fn mesh(
    name: i32,
    palette: i32,
    positions: &[[i16; 3]],
    faces: &[[u16; 3]],
    groups: &[(u16, u16)],
    skin: &[(u16, u16)],
) -> Vec<u8> {
    mesh_with_flags(name, palette, positions, faces, groups, skin, 0x0001_8003)
}

/// [`mesh`] with the mesh's own 0x36 flags; its +0x14 reference is empty.
pub(crate) fn mesh_with_flags(
    name: i32,
    palette: i32,
    positions: &[[i16; 3]],
    faces: &[[u16; 3]],
    groups: &[(u16, u16)],
    skin: &[(u16, u16)],
    flags: u32,
) -> Vec<u8> {
    let count = |n: usize| u16::try_from(n).unwrap();
    let mut body = words(&[name.cast_unsigned(), flags, palette.cast_unsigned()]);
    body.extend([0_u8; 12 + 12 + 12 + 4 + 24]);
    let vertices = count(positions.len());
    for n in [
        vertices,
        vertices,
        vertices,
        0,
        count(faces.len()),
        count(skin.len()),
        count(groups.len()),
        1,
        0,
        0,
    ] {
        body.extend(n.to_le_bytes());
    }
    for position in positions {
        for axis in position {
            body.extend(axis.to_le_bytes());
        }
    }
    body.extend([0_u8; 4].repeat(positions.len()));
    body.extend([0_u8, 0, 127].repeat(positions.len()));
    for face in faces {
        body.extend(0_u16.to_le_bytes());
        for vertex in face {
            body.extend(vertex.to_le_bytes());
        }
    }
    for (first, second) in skin.iter().chain(groups) {
        body.extend(first.to_le_bytes());
        body.extend(second.to_le_bytes());
    }
    body.extend(vertices.to_le_bytes());
    body.extend(0_u16.to_le_bytes());
    body
}

/// A 0x37 vertex animation of one vertex over `frames` frames, with the
/// alignment padding the fragment's length calls for.
pub(crate) fn vertex_animation(name: i32, frames: u16) -> Vec<u8> {
    let mut body = words(&[name.cast_unsigned(), 0]);
    for word in [1_u16, frames, 100, 0, 9] {
        body.extend(word.to_le_bytes());
    }
    for frame in 0..frames.cast_signed() {
        for axis in [frame, 0, 0] {
            body.extend(axis.to_le_bytes());
        }
    }
    body
}

/// The bytes of an S3D archive holding `files`.
pub(crate) fn archive(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
    for (file, bytes) in files {
        writer.insert(*file, bytes.as_slice()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Damages the first file written to an S3D archive: its first block says it
/// holds a byte less than it does. The rest still reads.
pub(crate) fn damage_first_block(archive: &mut [u8]) {
    // The archive's 12-byte header, then the block's packed size.
    let declared = &mut archive[16..20];
    let size = u32::from_le_bytes(declared.try_into().unwrap());
    declared.copy_from_slice(&(size - 1).to_le_bytes());
}

/// Writes an S3D archive holding `files` into `directory`.
pub(crate) fn write_archive(directory: &Path, name: &str, files: &[(&str, Vec<u8>)]) {
    std::fs::write(directory.join(name), archive(files)).unwrap();
}
