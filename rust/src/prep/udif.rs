//! Apple UDIF (`koly`) DMG extractor. Converts a compressed UDIF image into a raw APFS image
//! in place, using only crates already in Cargo.toml (`base64`, `flate2`, `lzfse_rust`).

use base64::Engine;
use flate2::read::ZlibDecoder;
use std::fs::{self, File};
use std::io::{Cursor, Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

fn bad(m: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::InvalidData, m.to_string())
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn be_u64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

struct Chunk {
    kind: u32,
    sector: u64,
    sectors: u64,
    comp_off: u64,
    comp_len: u64,
}

struct Partition {
    name: String,
    chunks: Vec<Chunk>,
}

/// If `path` is a UDIF DMG (trailing 512-byte `koly` header), extracts its APFS partition
/// to a sibling file, deletes the compressed source to save space, and renames the raw image
/// back to `path`. Returns `Ok(false)` untouched for non-UDIF images (iOS 18 / iOS 27).
pub fn unpack_if_udif(path: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<bool> {
    let f = File::open(path)?;
    let size = f.metadata()?.len();
    if size < 512 {
        return Ok(false);
    }
    let mut koly = [0u8; 512];
    f.read_exact_at(&mut koly, size - 512)?;
    if &koly[0..4] != b"koly" {
        return Ok(false);
    }

    let data_fork_off = be_u64(&koly[24..32]);
    let xml_off = be_u64(&koly[216..224]);
    let xml_len = be_u64(&koly[224..232]);
    if xml_off + xml_len > size {
        return Err(bad("UDIF: XML plist is truncated"));
    }

    let mut xml_buf = vec![0u8; xml_len as usize];
    f.read_exact_at(&mut xml_buf, xml_off)?;
    let xml = String::from_utf8(xml_buf).map_err(|_| bad("UDIF: XML plist is not UTF-8"))?;

    let parts = parse_blkx(&xml)?;
    if parts.is_empty() {
        return Err(bad("UDIF: no blkx partitions found"));
    }

    let part = pick_partition(&f, data_fork_off, &parts)?;
    let total_sectors: u64 = part
        .chunks
        .iter()
        .filter(|c| c.kind != 0xffff_ffff && c.kind != 0x7fff_fffe)
        .map(|c| c.sector + c.sectors)
        .max()
        .unwrap_or(0);

    let raw_path = path.with_extension("raw.dmg");
    let _ = fs::remove_file(&raw_path);
    {
        let mut out = File::create(&raw_path)?;
        let mut done_sectors = 0u64;
        let mut max_end = 0u64;
        let mut raw_buf = vec![0u8; 1 << 20];

        for c in &part.chunks {
            if c.kind == 0xffff_ffff {
                break;
            }
            if c.kind == 0x7fff_fffe {
                continue;
            }
            let out_off = c.sector.saturating_mul(512);
            let expected = c.sectors.saturating_mul(512);
            match c.kind {
                0x0000_0000 | 0x0000_0002 => {
                    // Zero-fill or ignored: advance file length lazily.
                    max_end = max_end.max(out_off + expected);
                }
                0x0000_0001 => {
                    out.seek(SeekFrom::Start(out_off))?;
                    let mut pos = data_fork_off + c.comp_off;
                    let mut left = c.comp_len;
                    while left > 0 {
                        let n = (left as usize).min(raw_buf.len());
                        f.read_exact_at(&mut raw_buf[..n], pos)?;
                        out.write_all(&raw_buf[..n])?;
                        pos += n as u64;
                        left -= n as u64;
                    }
                    max_end = max_end.max(out_off + c.comp_len);
                }
                0x8000_0005 => {
                    let mut comp = vec![0u8; c.comp_len as usize];
                    f.read_exact_at(&mut comp, data_fork_off + c.comp_off)?;
                    out.seek(SeekFrom::Start(out_off))?;
                    let mut dec = ZlibDecoder::new(Cursor::new(&comp));
                    let written = std::io::copy(&mut dec, &mut out)?;
                    max_end = max_end.max(out_off + written);
                }
                0x8000_0007 => {
                    let mut comp = vec![0u8; c.comp_len as usize];
                    f.read_exact_at(&mut comp, data_fork_off + c.comp_off)?;
                    let mut dec = Vec::new();
                    lzfse_rust::decode_bytes(&comp, &mut dec)
                        .map_err(|e| bad(format!("UDIF: LZFSE decode failed: {e}")))?;
                    out.seek(SeekFrom::Start(out_off))?;
                    out.write_all(&dec)?;
                    max_end = max_end.max(out_off + dec.len() as u64);
                }
                other => {
                    let _ = fs::remove_file(&raw_path);
                    return Err(bad(format!(
                        "UDIF: unsupported chunk type 0x{other:08x} in '{}'",
                        part.name
                    )));
                }
            }
            done_sectors += c.sectors;
            progress(done_sectors, total_sectors);
        }
        out.set_len(max_end)?;
        out.flush()?;
    }

    drop(f);
    fs::remove_file(path)?;
    fs::rename(&raw_path, path)?;
    Ok(true)
}

fn pick_partition<'a>(f: &File, data_fork_off: u64, parts: &'a [Partition]) -> Result<&'a Partition> {
    if let Some(p) = parts.iter().find(|p| p.name.to_ascii_uppercase().contains("APFS")) {
        return Ok(p);
    }
    for p in parts {
        if let Some(c) = p.chunks.iter().find(|c| matches!(c.kind, 0x1 | 0x8000_0005 | 0x8000_0007) && c.comp_len > 0) {
            let mut head = [0u8; 64];
            let got = match c.kind {
                0x1 => {
                    let n = (c.comp_len as usize).min(head.len());
                    f.read_exact_at(&mut head[..n], data_fork_off + c.comp_off).ok().map(|_| n)
                }
                0x8000_0005 => {
                    let mut comp = vec![0u8; c.comp_len as usize];
                    if f.read_exact_at(&mut comp, data_fork_off + c.comp_off).is_ok() {
                        let mut dec = ZlibDecoder::new(Cursor::new(&comp));
                        dec.read(&mut head).ok()
                    } else {
                        None
                    }
                }
                0x8000_0007 => {
                    let mut comp = vec![0u8; c.comp_len as usize];
                    if f.read_exact_at(&mut comp, data_fork_off + c.comp_off).is_ok() {
                        {
                            let mut d = Vec::new();
                            lzfse_rust::decode_bytes(&comp, &mut d).ok().map(|_| {
                                let n = d.len().min(head.len());
                                head[..n].copy_from_slice(&d[..n]);
                                n
                            })
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(n) = got {
                if n >= 0x24 && &head[0x20..0x24] == b"NXSB" {
                    return Ok(p);
                }
            }
        }
    }
    parts
        .iter()
        .max_by_key(|p| p.chunks.iter().map(|c| c.sectors).sum::<u64>())
        .ok_or_else(|| bad("UDIF: empty partition list"))
}

fn parse_blkx(xml: &str) -> Result<Vec<Partition>> {
    let key_pos = xml.find("<key>blkx</key>").ok_or_else(|| bad("UDIF: missing blkx key"))?;
    let after = &xml[key_pos..];
    let arr_start = after.find("<array>").ok_or_else(|| bad("UDIF: missing blkx array"))? + "<array>".len();
    let arr_body = &after[arr_start..];
    let arr_end = arr_body.find("</array>").ok_or_else(|| bad("UDIF: unterminated blkx array"))?;
    let mut cur = &arr_body[..arr_end];

    let mut out = Vec::new();
    while let Some(ds) = cur.find("<dict>") {
        let rest = &cur[ds + "<dict>".len()..];
        let de = rest.find("</dict>").ok_or_else(|| bad("UDIF: unterminated blkx dict"))?;
        let dict = &rest[..de];
        cur = &rest[de + "</dict>".len()..];

        let name = extract_tag(dict, "Name", "string").unwrap_or_default();
        let data_b64 = match extract_tag(dict, "Data", "data") {
            Some(s) => s,
            None => continue,
        };
        let cleaned: String = data_b64.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let mish = base64::engine::general_purpose::STANDARD
            .decode(&cleaned)
            .map_err(|e| bad(format!("UDIF: bad base64 in blkx '{name}': {e}")))?;
        let chunks = parse_mish(&mish)?;
        out.push(Partition { name, chunks });
    }
    Ok(out)
}

fn extract_tag(dict: &str, key: &str, tag: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let kp = dict.find(&needle)?;
    let rest = &dict[kp + needle.len()..];
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let ts = rest.find(&open)? + open.len();
    let te = rest[ts..].find(&close)?;
    Some(rest[ts..ts + te].to_string())
}

fn parse_mish(b: &[u8]) -> Result<Vec<Chunk>> {
    if b.len() < 204 || &b[0..4] != b"mish" {
        return Err(bad("UDIF: invalid mish block"));
    }
    let count = be_u32(&b[200..204]) as usize;
    let need = 204 + count.checked_mul(40).ok_or_else(|| bad("UDIF: mish overflow"))?;
    if b.len() < need {
        return Err(bad("UDIF: truncated mish table"));
    }
    let mut chunks = Vec::with_capacity(count);
    for i in 0..count {
        let e = &b[204 + i * 40..204 + (i + 1) * 40];
        chunks.push(Chunk {
            kind: be_u32(&e[0..4]),
            sector: be_u64(&e[8..16]),
            sectors: be_u64(&e[16..24]),
            comp_off: be_u64(&e[24..32]),
            comp_len: be_u64(&e[32..40]),
        });
    }
    Ok(chunks)
}