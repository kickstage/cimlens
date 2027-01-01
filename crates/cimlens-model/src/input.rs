//! The bytes a graph is kept as, and zip archives taken apart.
//!
//! Zip entries are inflated with libdeflate, which needs the whole compressed
//! entry and the uncompressed size up front; the zip central directory gives
//! both.

use std::io;
use std::ops::Deref;

pub enum Buf {
    Mmap(memmap2::Mmap),
    Owned(Vec<u8>),
    /// The same bytes held by more than one model: a file as it was before objects were added or removed.
    Shared(std::sync::Arc<Buf>),
}

impl Deref for Buf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Buf::Mmap(m) => m,
            Buf::Owned(v) => v,
            Buf::Shared(b) => b,
        }
    }
}

pub struct Source {
    pub name: String,
    pub data: Buf,
}

pub fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// Entries of a zip archive held in memory whose path passes `keep`, with their contents.
pub fn zip_files(zip: &[u8], keep: impl Fn(&str) -> bool) -> io::Result<Vec<(String, Vec<u8>)>> {
    central_directory(zip)?.iter().filter(|e| !e.name.ends_with('/') && keep(&e.name)).map(|e| Ok((e.name.clone(), inflate(zip, e)?))).collect()
}

/// An entry of a zip archive, as its directory lists it.
pub struct Entry {
    pub name: String,
    method: u16,
    csize: u64,
    usize: u64,
    header: u64,
}

fn u16le(b: &[u8], at: usize) -> io::Result<u64> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u64).ok_or_else(|| bad("zip: truncated"))
}
fn u32le(b: &[u8], at: usize) -> io::Result<u64> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as u64).ok_or_else(|| bad("zip: truncated"))
}
fn u64le(b: &[u8], at: usize) -> io::Result<u64> {
    b.get(at..at + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| bad("zip: truncated"))
}

/// What a zip archive held in memory lists as its entries.
pub fn central_directory(z: &[u8]) -> io::Result<Vec<Entry>> {
    if z.len() < 22 {
        return Err(bad("zip: too short"));
    }
    let tail = z.len().saturating_sub(22 + 65535);
    let eocd = tail + memchr::memmem::rfind(&z[tail..], b"PK\x05\x06").ok_or_else(|| bad("zip: no end record"))?;
    let mut count = u16le(z, eocd + 10)?;
    let mut offset = u32le(z, eocd + 16)?;
    if (offset == 0xFFFF_FFFF || count == 0xFFFF) && eocd >= 20 && &z[eocd - 20..eocd - 16] == b"PK\x06\x07" {
        let rec = u64le(z, eocd - 20 + 8)? as usize;
        count = u64le(z, rec + 32)?;
        offset = u64le(z, rec + 48)?;
    }
    let mut at = offset as usize;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if z.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(bad("zip: bad central directory entry"));
        }
        let method = u16le(z, at + 10)? as u16;
        let mut csize = u32le(z, at + 20)?;
        let mut usize = u32le(z, at + 24)?;
        let nlen = u16le(z, at + 28)? as usize;
        let xlen = u16le(z, at + 30)? as usize;
        let clen = u16le(z, at + 32)? as usize;
        let mut header = u32le(z, at + 42)?;
        let name = z.get(at + 46..at + 46 + nlen).ok_or_else(|| bad("zip: truncated"))?;
        let extra = z.get(at + 46 + nlen..at + 46 + nlen + xlen).ok_or_else(|| bad("zip: truncated"))?;
        // Zip64 extra field: 64-bit values for whichever fields overflowed, in this order.
        let mut x = 0;
        while x + 4 <= extra.len() {
            let id = u16le(extra, x)?;
            let len = u16le(extra, x + 2)? as usize;
            if id == 1 {
                let mut f = x + 4;
                if usize == 0xFFFF_FFFF {
                    usize = u64le(extra, f)?;
                    f += 8;
                }
                if csize == 0xFFFF_FFFF {
                    csize = u64le(extra, f)?;
                    f += 8;
                }
                if header == 0xFFFF_FFFF {
                    header = u64le(extra, f)?;
                }
            }
            x += 4 + len;
        }
        out.push(Entry { name: String::from_utf8_lossy(name).into_owned(), method, csize, usize, header });
        at += 46 + nlen + xlen + clen;
    }
    Ok(out)
}

/// The contents of an entry.
pub fn inflate(z: &[u8], e: &Entry) -> io::Result<Vec<u8>> {
    let h = e.header as usize;
    if z.get(h..h + 4) != Some(b"PK\x03\x04") {
        return Err(bad("zip: bad local header"));
    }
    let start = h + 30 + u16le(z, h + 26)? as usize + u16le(z, h + 28)? as usize;
    let raw = z.get(start..start + e.csize as usize).ok_or_else(|| bad("zip: truncated entry"))?;
    match e.method {
        0 => Ok(raw.to_vec()),
        8 => {
            let mut out = vec![0u8; e.usize as usize];
            let n = libdeflater::Decompressor::new().deflate_decompress(raw, &mut out).map_err(|err| bad(format!("zip: {}: {err}", e.name)))?;
            out.truncate(n);
            Ok(out)
        }
        m => Err(bad(format!("zip: {}: unsupported compression method {m}", e.name))),
    }
}
