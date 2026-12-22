// Direct read of the NTFS MFT (administrator rights only, from the helper service).
// Reads the volume index in large blocks and rebuilds the folder tree with its sizes.
// If anything doesn't add up (another file system, inconsistent sizes) it returns an error and the normal walk is used.
use crate::{
    disk::{Node, NmEntry, ScanResult, Summary, KEEP_DIR, KEEP_FILE, MAX_CHILDREN},
    ops::Out,
    util::unix_secs,
};
use std::{
    fs::OpenOptions,
    os::windows::{fs::FileExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::PathBuf,
    time::{Instant, SystemTime},
};
use windows_sys::Win32::System::IO::DeviceIoControl;

const FSCTL_GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;
const ROOT: usize = 5;

#[derive(Default, Clone)]
struct MRec {
    parent: u32,
    size: u64,
    mtime: u64,
    used: bool,
    dir: bool,
    name: Option<Box<str>>,
}

// Reads outside the record give 0 instead of a panic: a damaged record must never stop the service
// (the release build aborts on a panic)
fn bytes_at<const N: usize>(b: &[u8], o: usize) -> [u8; N] {
    o.checked_add(N).and_then(|e| b.get(o..e)).and_then(|s| s.try_into().ok()).unwrap_or([0; N])
}
fn u16_at(b: &[u8], o: usize) -> u16 { u16::from_le_bytes(bytes_at(b, o)) }
fn u32_at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(bytes_at(b, o)) }
fn u64_at(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(bytes_at(b, o)) }

fn fixup(buf: &mut [u8]) -> bool {
    if buf.len() < 48 || &buf[0..4] != b"FILE" {
        return false;
    }
    let off = u16_at(buf, 4) as usize;
    let cnt = u16_at(buf, 6) as usize;
    if cnt < 2 || off + cnt * 2 > buf.len() {
        return false;
    }
    let stride = buf.len() / (cnt - 1);
    let usn = u16_at(buf, off);
    for i in 1..cnt {
        let pos = i * stride - 2;
        if pos + 2 > buf.len() || u16_at(buf, pos) != usn {
            return false;
        }
        buf[pos] = buf[off + 2 * i];
        buf[pos + 1] = buf[off + 2 * i + 1];
    }
    true
}

fn data_runs(b: &[u8], mut p: usize) -> Vec<(i64, u64)> {
    let mut runs = vec![];
    let mut lcn: i64 = 0;
    while p < b.len() && b[p] != 0 {
        let h = b[p];
        let ln = (h & 0x0F) as usize;
        let lo = (h >> 4) as usize;
        p += 1;
        if p + ln + lo > b.len() || ln == 0 || ln > 8 || lo > 8 {
            break;
        }
        let mut len: u64 = 0;
        for i in 0..ln { len |= (b[p + i] as u64) << (8 * i); }
        p += ln;
        if lo > 0 {
            let mut off: i64 = 0;
            for i in 0..lo { off |= (b[p + i] as i64) << (8 * i); }
            // An 8-byte offset already uses all 64 bits (shifting by 64 would overflow)
            if lo < 8 && b[p + lo - 1] & 0x80 != 0 { off -= 1i64 << (8 * lo); }
            lcn = lcn.wrapping_add(off);
            runs.push((lcn, len));
        }
        p += lo;
    }
    runs
}

struct Parsed {
    base: u64,
    rec: MRec,
    ext_size: Option<u64>,
}

fn parse(buf: &mut [u8]) -> Option<Parsed> {
    if !fixup(buf) {
        return None;
    }
    let len = buf.len();
    let flags = u16_at(buf, 0x16);
    if flags & 1 == 0 {
        return None;
    }
    let base = u64_at(buf, 0x20) & 0x0000_FFFF_FFFF_FFFF;
    let mut r = MRec { used: true, dir: flags & 2 != 0, ..Default::default() };
    let mut best_ns = 255u8;
    let mut name: Option<String> = None;
    let mut data_size: Option<u64> = None;
    let mut attr_list = false;
    let mut off = u16_at(buf, 0x14) as usize;
    while off + 16 <= len {
        let typ = u32_at(buf, off);
        if typ == 0xFFFF_FFFF { break; }
        let alen = u32_at(buf, off + 4) as usize;
        if alen < 16 || off + alen > len { break; }
        let nonres = buf[off + 8];
        let name_len = buf[off + 9];
        match typ {
            0x10 if nonres == 0 => {
                let v = off + u16_at(buf, off + 0x14) as usize;
                if v + 16 <= len { r.mtime = u64_at(buf, v + 8); }
            }
            0x20 => attr_list = true,
            0x30 if nonres == 0 => {
                let v = off + u16_at(buf, off + 0x14) as usize;
                if v + 0x42 <= len {
                    let nlen = buf[v + 0x40] as usize;
                    let ns = buf[v + 0x41];
                    // Namespaces: 1 Win32, 3 Win32 and DOS, 0 POSIX; 2 (DOS 8.3) is ignored
                    let rank = match ns { 1 | 3 => 0, 0 => 1, _ => 9 };
                    if rank < best_ns && v + 0x42 + nlen * 2 <= len {
                        best_ns = rank;
                        r.parent = (u64_at(buf, v) & 0x0000_FFFF_FFFF_FFFF) as u32;
                        let w: Vec<u16> = (0..nlen).map(|i| u16_at(buf, v + 0x42 + i * 2)).collect();
                        name = Some(String::from_utf16_lossy(&w));
                    }
                }
            }
            0x80 if name_len == 0 => {
                if nonres == 0 {
                    data_size = Some(u32_at(buf, off + 0x10) as u64);
                } else if u64_at(buf, off + 0x10) == 0 && off + 0x38 <= len {
                    data_size = Some(u64_at(buf, off + 0x30));
                }
            }
            _ => {}
        }
        off += alen;
    }
    if base != 0 {
        return Some(Parsed { base, rec: r, ext_size: data_size });
    }
    r.size = if r.dir { 0 } else { data_size.unwrap_or(0) };
    if r.dir || r.size >= KEEP_FILE || attr_list {
        r.name = name.map(|s| s.into_boxed_str());
    } else if name.as_deref().map(|n| n.eq_ignore_ascii_case("node_modules")).unwrap_or(false) {
        r.name = name.map(|s| s.into_boxed_str());
    }
    Some(Parsed { base: 0, rec: r, ext_size: None })
}

pub fn scan(root: &str, out: Out) -> Result<ScanResult, String> {
    let started = Instant::now();
    let letter = root.chars().next().ok_or("root")?;
    let vol = OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(format!("\\\\.\\{letter}:"))
        .map_err(|e| format!("volume: {e}"))?;
    let mut vd = [0u8; 96];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(vol.as_raw_handle() as _, FSCTL_GET_NTFS_VOLUME_DATA, std::ptr::null(), 0, vd.as_mut_ptr() as _, 96, &mut ret, std::ptr::null_mut())
    };
    if ok == 0 {
        return Err("not an NTFS volume".into());
    }
    let total_clusters = u64_at(&vd, 16);
    let free_clusters = u64_at(&vd, 24);
    let cluster = u32_at(&vd, 44) as u64;
    let rec_size = u32_at(&vd, 48) as usize;
    let mft_valid = u64_at(&vd, 56);
    let mft_lcn = u64_at(&vd, 64);
    if cluster == 0 || rec_size == 0 {
        return Err("invalid geometry".into());
    }
    out("Read the volume MFT", "cmd");

    // Record 0: the MFT itself and its fragments on disk
    let mut first = vec![0u8; cluster.max(rec_size as u64) as usize];
    vol.seek_read(&mut first, mft_lcn * cluster).map_err(|e| e.to_string())?;
    let mut r0 = first[..rec_size].to_vec();
    if !fixup(&mut r0) {
        return Err("invalid record 0".into());
    }
    let mut runs = vec![];
    let mut off = u16_at(&r0, 0x14) as usize;
    while off + 16 <= rec_size {
        let typ = u32_at(&r0, off);
        if typ == 0xFFFF_FFFF { break; }
        let alen = u32_at(&r0, off + 4) as usize;
        if alen < 16 { break; }
        if typ == 0x80 && r0[off + 8] == 1 && r0[off + 9] == 0 {
            runs = data_runs(&r0, off + u16_at(&r0, off + 0x20) as usize);
            break;
        }
        off += alen;
    }
    if runs.is_empty() {
        return Err("no MFT fragments".into());
    }

    let total = (mft_valid / rec_size as u64) as usize;
    let mut recs: Vec<MRec> = vec![MRec::default(); total];
    let mut ext: Vec<(u32, u64)> = vec![];
    let chunk = (8 * 1024 * 1024 / cluster as usize).max(1) * cluster as usize;
    let mut buf = vec![0u8; chunk];
    let mut idx = 0usize;
    let mut chunks = 0u32;
    'outer: for (lcn, len) in runs {
        let mut done: u64 = 0;
        let bytes = len * cluster;
        while done < bytes {
            let n = ((bytes - done) as usize).min(chunk);
            vol.seek_read(&mut buf[..n], lcn as u64 * cluster + done).map_err(|e| e.to_string())?;
            for rec in buf[..n].chunks_exact_mut(rec_size) {
                if idx >= total { break 'outer; }
                if let Some(p) = parse(rec) {
                    if p.base != 0 {
                        if let Some(s) = p.ext_size { ext.push((p.base as u32, s)); }
                    } else {
                        recs[idx] = p.rec;
                    }
                }
                idx += 1;
            }
            done += n as u64;
            chunks += 1;
            if chunks % 32 == 0 {
                out(&format!("  records: {idx} of {total}"), "dim");
            }
        }
    }
    for (b, s) in ext {
        if let Some(r) = recs.get_mut(b as usize) { if !r.dir { r.size = r.size.max(s); } }
    }
    out(&format!("  records read: {idx}"), "dim");

    let res = build(&recs, root, started)?;
    let used = (total_clusters - free_clusters) * cluster;
    if res.summary.size < used / 2 {
        return Err(format!("inconsistent size ({} of {} bytes)", res.summary.size, used));
    }
    Ok(res)
}

fn build(recs: &[MRec], root: &str, started: Instant) -> Result<ScanResult, String> {
    let n = recs.len();
    if n <= ROOT || !recs[ROOT].dir {
        return Err("no root folder".into());
    }
    let valid_parent = |i: usize| -> Option<usize> {
        let p = recs[i].parent as usize;
        if i == ROOT || p >= n || !recs[p].used || !recs[p].dir || p == i { None } else { Some(p) }
    };
    // Children in a flat array (start indices per folder)
    let mut count = vec![0u32; n + 1];
    for i in 0..n {
        if recs[i].used { if let Some(p) = valid_parent(i) { count[p] += 1; } }
    }
    let mut start = vec![0u32; n + 1];
    for i in 0..n { start[i + 1] = start[i] + count[i]; }
    let mut fill = start.clone();
    let mut kids = vec![0u32; start[n] as usize];
    for i in 0..n {
        if recs[i].used { if let Some(p) = valid_parent(i) { kids[fill[p] as usize] = i as u32; fill[p] += 1; } }
    }
    // Sizes per folder (non-recursive post-order walk)
    let mut total = vec![0u64; n];
    let mut files = vec![0u64; n];
    let mut visited = vec![false; n];
    let mut nm: Vec<usize> = vec![];
    let mut stack: Vec<(usize, bool, bool)> = vec![(ROOT, false, false)];
    let (mut nfiles, mut ndirs) = (0u64, 0u64);
    while let Some((i, post, in_nm)) = stack.pop() {
        if post {
            let mut t = 0;
            let mut f = 0;
            for &k in &kids[start[i] as usize..start[i + 1] as usize] {
                let k = k as usize;
                if recs[k].dir { t += total[k]; f += files[k]; } else { t += recs[k].size; f += 1; }
            }
            total[i] = t;
            files[i] = f;
            continue;
        }
        if visited[i] { continue; }
        visited[i] = true;
        ndirs += 1;
        let is_nm = recs[i].name.as_deref().map(|s| s.eq_ignore_ascii_case("node_modules")).unwrap_or(false);
        if is_nm && !in_nm { nm.push(i); }
        stack.push((i, true, in_nm));
        for &k in &kids[start[i] as usize..start[i + 1] as usize] {
            let k = k as usize;
            if recs[k].dir { stack.push((k, false, in_nm || is_nm)); } else { nfiles += 1; }
        }
    }
    let path_of = |mut i: usize| -> String {
        let mut parts = vec![];
        let mut guard = 0;
        while i != ROOT && guard < 512 {
            parts.push(recs[i].name.as_deref().unwrap_or("?").to_string());
            i = recs[i].parent as usize;
            guard += 1;
        }
        parts.reverse();
        format!("{}{}", root.trim_end_matches('\\').to_string() + "\\", parts.join("\\"))
    };
    let node_modules: Vec<NmEntry> = nm.into_iter().map(|i| NmEntry {
        path: path_of(i),
        size: total[i],
        modified: if recs[i].mtime > 116_444_736_000_000_000 { (recs[i].mtime - 116_444_736_000_000_000) / 10_000_000 } else { 0 },
    }).collect();

    // Tree pruned the same way as the normal walk
    fn make(i: usize, name: String, recs: &[MRec], kids: &[u32], start: &[u32], total: &[u64], files: &[u64]) -> Node {
        let mut keep = vec![];
        let (mut small, mut small_files) = (0u64, 0u64);
        for &k in &kids[start[i] as usize..start[i + 1] as usize] {
            let k = k as usize;
            let r = &recs[k];
            if r.dir {
                if total[k] >= KEEP_DIR { keep.push((k, true)); } else { small += total[k]; small_files += files[k]; }
            } else if r.size >= KEEP_FILE && r.name.is_some() {
                keep.push((k, false));
            } else {
                small += r.size;
                small_files += 1;
            }
        }
        keep.sort_by(|a, b| {
            let sa = if a.1 { total[a.0] } else { recs[a.0].size };
            let sb = if b.1 { total[b.0] } else { recs[b.0].size };
            sb.cmp(&sa)
        });
        let mut children = vec![];
        for (j, (k, is_dir)) in keep.into_iter().enumerate() {
            let size = if is_dir { total[k] } else { recs[k].size };
            if j >= MAX_CHILDREN {
                small += size;
                small_files += if is_dir { files[k] } else { 1 };
                continue;
            }
            let nm = recs[k].name.as_deref().unwrap_or("?").to_string();
            children.push(if is_dir { make(k, nm, recs, kids, start, total, files) } else { Node { name: nm, size, files: 1, kind: 1, denied: false, children: vec![] } });
        }
        if small > 0 {
            children.push(Node { name: String::new(), size: small, files: small_files, kind: 2, denied: false, children: vec![] });
        }
        Node { name, size: total[i], files: files[i], kind: 0, denied: false, children }
    }
    let root_name = root.to_string();
    let tree = std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(s, || make(ROOT, root_name.clone(), recs, &kids, &start, &total, &files))
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "build".to_string())
    })?;
    let summary = Summary {
        root: root.to_string(),
        size: tree.size,
        files: nfiles,
        dirs: ndirs,
        denied: 0,
        elapsed_ms: started.elapsed().as_millis() as u64,
        finished_at: unix_secs(SystemTime::now()),
        cancelled: false,
    };
    let mut node_modules = node_modules;
    node_modules.sort_by(|a, b| b.size.cmp(&a.size));
    Ok(ScanResult { root: PathBuf::from(root), tree, summary, node_modules })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small deterministic random numbers, so a failure can be repeated
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn fill(&mut self, b: &mut [u8]) {
            for x in b.iter_mut() {
                *x = self.next() as u8;
            }
        }
    }

    /// A 1024-byte record that passes the update-sequence check (fixup)
    fn record(first_attr: u16) -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        b[0..4].copy_from_slice(b"FILE");
        b[4..6].copy_from_slice(&0x30u16.to_le_bytes()); // update sequence offset
        b[6..8].copy_from_slice(&3u16.to_le_bytes()); // number of entries
        b[0x30..0x32].copy_from_slice(&1u16.to_le_bytes()); // update sequence number
        b[510..512].copy_from_slice(&1u16.to_le_bytes());
        b[1022..1024].copy_from_slice(&1u16.to_le_bytes());
        b[0x14..0x16].copy_from_slice(&first_attr.to_le_bytes());
        b[0x16..0x18].copy_from_slice(&1u16.to_le_bytes()); // in use
        b
    }

    fn attr(b: &mut [u8], off: usize, typ: u32, len: u32, nonres: u8) {
        b[off..off + 4].copy_from_slice(&typ.to_le_bytes());
        b[off + 4..off + 8].copy_from_slice(&len.to_le_bytes());
        b[off + 8] = nonres;
    }

    #[test]
    fn a_valid_record_with_a_file_name_is_read() {
        let mut b = record(0x38);
        // $FILE_NAME (0x30), resident, at 0x38: parent 5, Win32 name "big"
        attr(&mut b, 0x38, 0x30, 0x68, 0);
        b[0x38 + 0x14..0x38 + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
        let v = 0x38 + 0x18;
        b[v..v + 8].copy_from_slice(&5u64.to_le_bytes());
        b[v + 0x40] = 3;
        b[v + 0x41] = 1;
        for (i, c) in "big".encode_utf16().enumerate() {
            b[v + 0x42 + i * 2..v + 0x44 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b[0x38 + 0x68..0x38 + 0x6C].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        b[0x16] = 3; // in use + directory
        let p = parse(&mut b).expect("record is valid");
        assert_eq!(p.base, 0);
        assert!(p.rec.dir);
        assert_eq!(p.rec.parent, 5);
        assert_eq!(p.rec.name.as_deref(), Some("big"));
    }

    #[test]
    fn records_that_are_not_in_use_or_have_bad_checks_are_ignored() {
        let mut b = record(0x38);
        b[0x16] = 0;
        assert!(parse(&mut b).is_none());
        let mut b = record(0x38);
        b[0..4].copy_from_slice(b"BAAD");
        assert!(parse(&mut b).is_none());
        let mut b = record(0x38);
        b[510] = 9; // the sequence number does not match
        assert!(parse(&mut b).is_none());
        assert!(parse(&mut []).is_none());
        assert!(parse(&mut [0u8; 47]).is_none());
    }

    #[test]
    fn an_attribute_that_ends_exactly_at_the_end_of_the_record_does_not_panic() {
        // The release build aborts on a panic, which would stop the whole SYSTEM service
        for typ in [0x10u32, 0x30, 0x80] {
            let mut b = record(1008);
            attr(&mut b, 1008, typ, 16, 0);
            let _ = parse(&mut b);
        }
    }

    #[test]
    fn random_records_never_panic() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..50_000 {
            let first = 0x30 + (rng.next() % 980) as u16;
            let mut b = record(first);
            let mut tail = vec![0u8; 1024 - 0x38];
            rng.fill(&mut tail);
            b[0x38..].copy_from_slice(&tail);
            // keep the update sequence valid so that the parser reaches the attributes
            b[510..512].copy_from_slice(&1u16.to_le_bytes());
            b[1022..1024].copy_from_slice(&1u16.to_le_bytes());
            b[0x16..0x18].copy_from_slice(&(1u16 | ((rng.next() % 2) as u16) << 1).to_le_bytes());
            let _ = parse(&mut b);
        }
    }

    #[test]
    fn random_bytes_never_panic_in_fixup_or_data_runs() {
        let mut rng = Rng(42);
        for _ in 0..20_000 {
            let n = (rng.next() % 2048) as usize;
            let mut b = vec![0u8; n];
            rng.fill(&mut b);
            let _ = fixup(&mut b);
            let _ = data_runs(&b, (rng.next() % 64) as usize);
        }
    }

    #[test]
    fn data_runs_are_decoded_including_negative_offsets() {
        // run 1: length 0x10 at cluster 0x100; run 2: length 4, offset -0x20 (relative to the first)
        let b = [0x21, 0x10, 0x00, 0x01, 0x11, 0x04, 0xE0, 0x00];
        assert_eq!(data_runs(&b, 0), vec![(0x100, 0x10), (0xE0, 4)]);
        assert!(data_runs(&[0x00], 0).is_empty());
        assert!(data_runs(&[0x08, 0x01], 0).is_empty(), "truncated run");
    }
}
