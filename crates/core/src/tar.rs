//! A small reader for tar files, for the programs that ZeeZou downloads on Linux and macOS.
//! The caller takes care of the compression (`.tar.gz` or `.tar.xz`).
//!
//! It reads regular files, folders, and links to a file in the same folder, such as
//! `libssl.so -> libssl.so.3`. It refuses anything else (other links, devices), because a link in an
//! archive is a way to write outside the folder. Paths that are absolute or that climb out with `..`
//! are refused too.

use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

/// The longest name or extra header that is read into memory.
const MAX_HEADER_DATA: u64 = 1024 * 1024;

pub struct Entry {
    /// Where the entry goes, relative to the folder it is unpacked in.
    pub path: PathBuf,
    pub is_dir: bool,
    /// The permission bits, such as 0o755.
    pub mode: u32,
    /// For a link: the file that it stands for, in the same folder as the link.
    pub link: Option<PathBuf>,
}

/// The text in a field of a header, up to the first zero byte.
fn text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn octal(field: &[u8]) -> Result<u64> {
    // A number with the top bit set is a different way to write big sizes. It is not needed here.
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        bail!("the archive uses a number format that is not supported");
    }
    let text = text(field);
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).with_context(|| format!("a number in the archive is wrong: {text:?}"))
}

/// Fills `block`. Returns false when the input ended before the first byte.
fn read_block(input: &mut impl Read, block: &mut [u8; 512]) -> Result<bool> {
    let mut filled = 0;
    while filled < block.len() {
        let n = input.read(&mut block[filled..]).context("cannot read the archive")?;
        if n == 0 {
            if filled == 0 {
                return Ok(false);
            }
            bail!("the archive ends in the middle of a block");
        }
        filled += n;
    }
    Ok(true)
}

fn skip(input: &mut impl Read, bytes: u64) -> Result<()> {
    io::copy(&mut input.take(bytes), &mut io::sink()).context("cannot read the archive")?;
    Ok(())
}

fn read_small(input: &mut impl Read, size: u64) -> Result<Vec<u8>> {
    if size > MAX_HEADER_DATA {
        bail!("the archive has a header that is too big");
    }
    let mut data = Vec::new();
    input.take(size).read_to_end(&mut data).context("cannot read the archive")?;
    Ok(data)
}

/// The records of a pax header: `<length> <key>=<value>\n`. Only `path` and `size` matter here.
fn pax(data: &[u8]) -> (Option<String>, Option<u64>) {
    let (mut path, mut size) = (None, None);
    let mut rest = data;
    while let Some(space) = rest.iter().position(|&b| b == b' ') {
        let Some(length) = std::str::from_utf8(&rest[..space]).ok().and_then(|n| n.parse::<usize>().ok()) else {
            break;
        };
        if length <= space + 1 || length > rest.len() {
            break;
        }
        let record = String::from_utf8_lossy(&rest[space + 1..length]).into_owned();
        rest = &rest[length..];
        if let Some((key, value)) = record.trim_end_matches('\n').split_once('=') {
            match key {
                "path" => path = Some(value.to_string()),
                "size" => size = value.parse().ok(),
                _ => {}
            }
        }
    }
    (path, size)
}

/// The path of an entry, made safe. `None` is a name with nothing in it, such as `./`.
fn safe_path(name: &str) -> Result<Option<PathBuf>> {
    let mut out = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => bail!("the archive holds a path that it should not: {name}"),
        }
    }
    Ok((!out.as_os_str().is_empty()).then_some(out))
}

/// The file that the link at `path` stands for. Only a plain name is accepted, so it cannot lead out of the folder.
fn link_target(path: &Path, target: &str) -> Result<PathBuf> {
    let mut parts = Path::new(target).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(name)), None) if !target.contains(['/', '\\']) => Ok(path.with_file_name(name)),
        _ => bail!("the archive holds a link that leaves its folder: {} -> {target}", path.display()),
    }
}

/// Goes through the archive. `each` gets every file and folder, and the contents of a file as a reader.
/// What `each` does not read is skipped.
pub fn walk<R: Read>(mut input: R, mut each: impl FnMut(&Entry, &mut dyn Read) -> Result<()>) -> Result<()> {
    let mut header = [0u8; 512];
    // A name that came in front of the next entry, from a pax or a GNU long-name header.
    let mut next_name: Option<String> = None;
    let mut next_size: Option<u64> = None;
    while read_block(&mut input, &mut header)? {
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let sum: u32 =
            header.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { u32::from(b) }).sum();
        if u64::from(sum) != octal(&header[148..156])? {
            bail!("the archive is damaged, or it is not a tar file");
        }
        let mut size = octal(&header[124..136])?;
        let kind = header[156];
        let padding = |size: u64| (512 - size % 512) % 512;
        match kind {
            // An extra header for the entry after it.
            b'x' => {
                let data = read_small(&mut input, size)?;
                skip(&mut input, padding(size))?;
                let (path, big) = pax(&data);
                next_name = path.or(next_name);
                next_size = big.or(next_size);
                continue;
            }
            // A long name for the entry after it (GNU).
            b'L' => {
                let data = read_small(&mut input, size)?;
                skip(&mut input, padding(size))?;
                next_name = Some(text(&data));
                continue;
            }
            // Settings for the whole archive.
            b'g' => {
                skip(&mut input, size + padding(size))?;
                continue;
            }
            _ => {}
        }
        let mut name = text(&header[0..100]);
        if &header[257..262] == b"ustar" {
            let prefix = text(&header[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        if let Some(long) = next_name.take() {
            name = long;
        }
        if let Some(big) = next_size.take() {
            size = big;
        }
        let is_dir = match kind {
            b'5' => true,
            b'0' | 0 | b'7' => name.ends_with('/'),
            b'2' => false,
            other => bail!(
                "the archive holds {name}, a link or a special file (type {}), which is not supported",
                other as char
            ),
        };
        let total = size + padding(size);
        let Some(path) = safe_path(&name)? else {
            skip(&mut input, total)?;
            continue;
        };
        let link = if kind == b'2' { Some(link_target(&path, &text(&header[157..257]))?) } else { None };
        let entry = Entry { path, is_dir, mode: octal(&header[100..108])? as u32 & 0o7777, link };
        let mut data = (&mut input).take(size);
        each(&entry, &mut data)?;
        // What the caller did not read, and the padding up to the next block.
        io::copy(&mut data, &mut io::sink()).context("cannot read the archive")?;
        skip(&mut input, padding(size))?;
    }
    Ok(())
}

/// Builds small archives for tests.
#[cfg(test)]
pub(crate) mod testing {
    fn block(name: &str, kind: u8, data: &[u8], mode: u32) -> Vec<u8> {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
        // A link has its target in the header, and no contents.
        let data = if kind == b'2' {
            h[157..157 + data.len()].copy_from_slice(data);
            &[]
        } else {
            data
        };
        h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        h[156] = kind;
        h[257..262].copy_from_slice(b"ustar");
        let sum: u32 =
            h.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { u32::from(b) }).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        h[155] = b' ';
        let mut out = h.to_vec();
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    /// A tar with these entries: (name, type, contents, mode). Type `b'0'` is a file, `b'5'` a folder, and
    /// `b'2'` a link, with the file it stands for as the contents.
    pub(crate) fn archive(entries: &[(&str, u8, &[u8], u32)]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, kind, data, mode) in entries {
            tar.extend(block(name, *kind, data, *mode));
        }
        tar.extend([0u8; 1024]);
        tar
    }

    /// The same, but the name of the first file is carried by a pax header.
    pub(crate) fn archive_with_pax_name(name: &str, data: &[u8]) -> Vec<u8> {
        let record = {
            let body = format!(" path={name}\n");
            let mut length = body.len() + 1;
            while (length.to_string().len() + body.len()) != length {
                length = length.to_string().len() + body.len();
            }
            format!("{length}{body}")
        };
        let mut tar = block("PaxHeader", b'x', record.as_bytes(), 0o644);
        tar.extend(block("short", b'0', data, 0o644));
        tar.extend([0u8; 1024]);
        tar
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{archive, archive_with_pax_name};
    use super::*;

    type Found = (String, bool, u32, Vec<u8>);

    fn list(bytes: &[u8]) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        walk(bytes, |entry, data| {
            let mut contents = Vec::new();
            data.read_to_end(&mut contents)?;
            found.push((entry.path.to_string_lossy().replace('\\', "/"), entry.is_dir, entry.mode, contents));
            Ok(())
        })?;
        Ok(found)
    }

    #[test]
    fn files_and_folders_are_read_with_their_contents_and_modes() {
        let bytes = archive(&[
            ("top/", b'5', b"", 0o755),
            ("top/php", b'0', b"binary", 0o755),
            ("top/notes.txt", b'0', &[b'x'; 700], 0o644),
        ]);
        let found = list(&bytes).unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!((found[0].0.as_str(), found[0].1), ("top", true));
        assert_eq!((found[1].0.as_str(), found[1].2, found[1].3.as_slice()), ("top/php", 0o755, &b"binary"[..]));
        // A file longer than one block, and the entries after it are still found.
        assert_eq!(found[2].3.len(), 700);
    }

    #[test]
    fn an_entry_that_the_caller_does_not_read_is_skipped() {
        let bytes = archive(&[("a", b'0', &[1u8; 1500], 0o644), ("b", b'0', b"second", 0o644)]);
        let mut names = Vec::new();
        walk(bytes.as_slice(), |entry, _| {
            names.push(entry.path.to_string_lossy().into_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn a_long_name_from_a_pax_header_is_used() {
        let long = format!("{}/file.txt", "folder".repeat(30));
        let found = list(&archive_with_pax_name(&long, b"data")).unwrap();
        assert_eq!(found[0].0, long);
        assert_eq!(found[0].3, b"data");
    }

    #[test]
    fn a_path_that_climbs_out_is_refused() {
        for bad in ["../evil", "a/../../evil", "/etc/passwd"] {
            let bytes = archive(&[(bad, b'0', b"x", 0o644)]);
            let error = format!("{:#}", list(&bytes).unwrap_err());
            assert!(error.contains("should not"), "{bad}: {error}");
        }
    }

    #[test]
    fn a_link_is_read_only_when_it_stays_in_its_folder() {
        let mut links = Vec::new();
        walk(archive(&[("lib/a.so", b'2', b"a.so.3", 0o777)]).as_slice(), |entry, _| {
            links.push((entry.path.clone(), entry.link.clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(links, [(Path::new("lib").join("a.so"), Some(Path::new("lib").join("a.so.3")))]);
        for bad in ["", ".", "..", "../a", "/etc/passwd", "sub/a", "sub\\a", "a/"] {
            let error = format!("{:#}", list(&archive(&[("lib/a", b'2', bad.as_bytes(), 0o777)])).unwrap_err());
            assert!(error.contains("leaves its folder"), "{bad}: {error}");
        }
        // A hard link and a device are never accepted.
        for kind in *b"13" {
            let error = format!("{:#}", list(&archive(&[("a", kind, b"", 0o644)])).unwrap_err());
            assert!(error.contains("not supported"), "{error}");
        }
    }

    #[test]
    fn a_name_with_nothing_in_it_is_skipped() {
        let found = list(&archive(&[("./", b'5', b"", 0o755), ("./a", b'0', b"x", 0o644)])).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "a");
    }

    #[test]
    fn a_damaged_or_foreign_file_is_an_error_in_plain_words() {
        let mut tar = archive(&[("a", b'0', b"x", 0o644)]);
        // Not a tar at all.
        assert!(list(b"this is not an archive").is_err());
        // A header that does not add up: change a byte in the name.
        tar[0] ^= 0x20;
        let error = format!("{:#}", list(&tar).unwrap_err());
        assert!(error.contains("damaged"), "{error}");
    }
}
