use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use qcow2::Qcow2Reader;

pub fn convert_qcow2_to_raw(input: PathBuf, output: PathBuf) -> Result<()> {
    let mut reader = Qcow2Reader::open(&input)
        .with_context(|| format!("open qcow2 image {}", input.display()))?;
    let virtual_size = reader.virtual_disk_size();
    if virtual_size == 0 || virtual_size % 512 != 0 {
        anyhow::bail!("qcow2 virtual size {virtual_size} is not a positive multiple of 512");
    }

    let mut out = File::create(&output)
        .with_context(|| format!("create raw output {}", output.display()))?;
    out.set_len(virtual_size)
        .with_context(|| format!("size raw output to {virtual_size}"))?;

    const CHUNK: usize = 1024 * 1024;
    let mut buf = vec![0u8; CHUNK];
    let mut written = 0u64;
    loop {
        let pos = reader.stream_position()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if buf[..n].iter().any(|b| *b != 0) {
            out.seek(SeekFrom::Start(pos))?;
            out.write_all(&buf[..n])?;
            written += n as u64;
        }
    }
    out.flush()?;
    println!(
        "VZSPIKE_CONVERT input={} output={} virtual_size={} nonzero_chunk_bytes={}",
        input.display(),
        output.display(),
        virtual_size,
        written
    );
    Ok(())
}
