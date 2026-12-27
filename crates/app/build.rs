//! Puts the icon of the app into `zeezou.exe`, so that Explorer, the Start menu, and shortcuts show it.
//!
//! The icon is the one that `src/icon.rs` draws. This script turns it into a Windows resource file
//! (`.res`) with no other tool or crate, and hands it to the linker. It does nothing on other systems.

#![allow(dead_code)]

#[path = "src/icon.rs"]
mod icon;

use std::path::PathBuf;
use std::{env, fs};

/// The sizes in the icon. Windows picks the one that fits.
const SIZES: [u32; 5] = [16, 32, 48, 64, 128];

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    // A `.res` file is for the linker of Visual C++. Other targets go without an icon in the file.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let path = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo")).join("icon.res");
    fs::write(&path, resource_file()).expect("cannot write the icon resource");
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

/// One picture of the icon as a DIB: a header, the pixels from the bottom row up, and an empty mask.
fn dib(size: u32) -> Vec<u8> {
    let rgba = icon::render(size, icon::Dot::None);
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes()); // size of this header
    out.extend_from_slice(&size.to_le_bytes()); // width
    out.extend_from_slice(&(size * 2).to_le_bytes()); // height: the picture and the mask
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&[0; 24]); // no compression, and the rest is unused
    for row in (0..size).rev() {
        for x in 0..size {
            let i = ((row * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]); // BGRA
        }
    }
    // The mask is all zero: the alpha of the pixels decides what shows.
    out.extend(std::iter::repeat_n(0u8, (size.div_ceil(32) * 4 * size) as usize));
    out
}

/// One entry of a `.res` file: a header of 32 bytes, then the data, padded to 4 bytes.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // version of the data
    out.extend_from_slice(&0x1030u16.to_le_bytes()); // movable, pure, discardable
    out.extend_from_slice(&0u16.to_le_bytes()); // no language
    out.extend_from_slice(&0u32.to_le_bytes()); // version
    out.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn resource_file() -> Vec<u8> {
    let mut out = Vec::new();
    // Every `.res` file starts with an empty entry.
    entry(&mut out, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes()); // an icon, not a cursor
    group.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    for (i, size) in SIZES.into_iter().enumerate() {
        let id = i as u16 + 1;
        let picture = dib(size);
        entry(&mut out, RT_ICON, id, &picture);
        group.push(size as u8); // width
        group.push(size as u8); // height
        group.extend_from_slice(&[0, 0]); // no palette
        group.extend_from_slice(&1u16.to_le_bytes()); // planes
        group.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        group.extend_from_slice(&(picture.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, &group);
    out
}
