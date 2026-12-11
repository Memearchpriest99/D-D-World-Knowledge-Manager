//! A minimal zip writer: deflated entries, no encryption, no zip64. Enough for a few log files.
use std::io::{self, Write};

use flate2::write::DeflateEncoder;
use flate2::Compression;

use crate::time::parts;

struct Entry {
    name: String,
    crc: u32,
    size: u32,
    compressed: u32,
    offset: u32,
}

/// Writes entries one by one, then the central directory on `finish`.
pub(crate) struct ZipWriter<W: Write> {
    out: W,
    written: u64,
    entries: Vec<Entry>,
    dos_time: u16,
    dos_date: u16,
}

impl<W: Write> ZipWriter<W> {
    /// `modified_ms` stamps every entry (ms since the Unix epoch, UTC).
    pub(crate) fn new(out: W, modified_ms: u64) -> Self {
        let p = parts(modified_ms);
        let year = (p.year.clamp(1980, 2107) - 1980) as u16;
        ZipWriter {
            out,
            written: 0,
            entries: Vec::new(),
            dos_time: ((p.hour as u16) << 11) | ((p.minute as u16) << 5) | (p.second as u16 / 2),
            dos_date: (year << 9) | ((p.month as u16) << 5) | p.day as u16,
        }
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    pub(crate) fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        if self.written > u32::MAX as u64 || data.len() > u32::MAX as usize / 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zip entry too large",
            ));
        }
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;
        let crc = crc32fast::hash(data);
        let offset = self.written as u32;
        let mut header = Vec::new();
        header.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        header.extend_from_slice(&20u16.to_le_bytes()); // version needed
        header.extend_from_slice(&0x0800u16.to_le_bytes()); // flags: UTF-8 names
        header.extend_from_slice(&8u16.to_le_bytes()); // deflate
        header.extend_from_slice(&self.dos_time.to_le_bytes());
        header.extend_from_slice(&self.dos_date.to_le_bytes());
        header.extend_from_slice(&crc.to_le_bytes());
        header.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        header.extend_from_slice(&(data.len() as u32).to_le_bytes());
        header.extend_from_slice(&(name.len() as u16).to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes());
        header.extend_from_slice(name.as_bytes());
        self.put(&header)?;
        self.put(&compressed)?;
        self.entries.push(Entry {
            name: name.to_string(),
            crc,
            size: data.len() as u32,
            compressed: compressed.len() as u32,
            offset,
        });
        Ok(())
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        let start = self.written as u32;
        let mut central = Vec::new();
        for e in &self.entries {
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes()); // made by
            central.extend_from_slice(&20u16.to_le_bytes()); // needed
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&8u16.to_le_bytes());
            central.extend_from_slice(&self.dos_time.to_le_bytes());
            central.extend_from_slice(&self.dos_date.to_le_bytes());
            central.extend_from_slice(&e.crc.to_le_bytes());
            central.extend_from_slice(&e.compressed.to_le_bytes());
            central.extend_from_slice(&e.size.to_le_bytes());
            central.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0u8; 8]); // extra, comment, disk, internal attrs
            central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            central.extend_from_slice(&e.offset.to_le_bytes());
            central.extend_from_slice(e.name.as_bytes());
        }
        let count = self.entries.len() as u16;
        let size = central.len() as u32;
        self.put(&central)?;
        let mut end = Vec::new();
        end.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        end.extend_from_slice(&[0u8; 4]); // disk numbers
        end.extend_from_slice(&count.to_le_bytes());
        end.extend_from_slice(&count.to_le_bytes());
        end.extend_from_slice(&size.to_le_bytes());
        end.extend_from_slice(&start.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        self.put(&end)?;
        self.out.flush()?;
        Ok(self.out)
    }
}
