use std::env;
use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=devices");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    let devices_dir = Path::new(&manifest_dir).join("devices");
    let mut files: Vec<String> = Vec::new();

    if let Ok(entries) = fs::read_dir(&devices_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    println!("cargo:rerun-if-changed=devices/{name}");
                    files.push(name.to_string());
                }
            }
        }
    }
    files.sort();

    let mut generated = String::from("pub const BUILTIN_TOMLS: &[(&str, &str)] = &[\n");
    for name in files {
        let abs = devices_dir.join(&name);
        let abs_str = abs.to_string_lossy().replace('\\', "/");
        generated.push_str(&format!("    ({name:?}, include_str!({abs_str:?})),\n"));
    }
    generated.push_str("];\n");

    fs::write(Path::new(&out_dir).join("builtin_devices.rs"), generated)
        .expect("write builtin_devices.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources(Path::new(&manifest_dir), Path::new(&out_dir));
    }
}

type ResourceEntry = (u16, Vec<u8>);
type ResourceGroup = (u16, Vec<ResourceEntry>);

fn embed_windows_resources(manifest_dir: &Path, out_dir: &Path) {
    let ico_bytes = fs::read(manifest_dir.join("assets/app.ico")).expect("read assets/app.ico");
    let manifest_bytes =
        fs::read(manifest_dir.join("assets/app.manifest")).expect("read assets/app.manifest");
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.3.0".to_string());

    let (icons, group_icon) = parse_ico_resources(&ico_bytes);
    let version_blob = build_version_info(&version);

    let mut types: Vec<ResourceGroup> = Vec::new();
    if !icons.is_empty() {
        types.push((3, icons));
        types.push((14, vec![(1, group_icon)]));
    }
    types.push((16, vec![(1, version_blob)]));
    types.push((24, vec![(1, manifest_bytes)]));
    types.sort_by_key(|(ty, _)| *ty);

    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_string());
    let (machine, reloc_type) = match arch.as_str() {
        "x86_64" => (0x8664u16, 0x0003u16),
        "aarch64" => (0xAA64u16, 0x0002u16),
        "x86" => (0x014Cu16, 0x0007u16),
        _ => return,
    };

    let coff = build_rsrc_coff(&types, machine, reloc_type);
    let obj_path = out_dir.join("app_resources.obj");
    fs::write(&obj_path, coff).expect("write app_resources.obj");
    println!("cargo:rustc-link-arg={}", obj_path.display());
}

fn parse_ico_resources(ico: &[u8]) -> (Vec<(u16, Vec<u8>)>, Vec<u8>) {
    if ico.len() < 6 {
        return (Vec::new(), Vec::new());
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if ico.len() < 6 + count * 16 {
        return (Vec::new(), Vec::new());
    }
    let mut icons = Vec::with_capacity(count);
    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&ico[0..6]);

    for idx in 0..count {
        let entry = &ico[6 + idx * 16..6 + (idx + 1) * 16];
        let bytes_in_res = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let image_offset =
            u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        if image_offset + bytes_in_res > ico.len() {
            continue;
        }
        let icon_id = (idx + 1) as u16;
        icons.push((
            icon_id,
            ico[image_offset..image_offset + bytes_in_res].to_vec(),
        ));
        group.extend_from_slice(&entry[0..12]);
        group.extend_from_slice(&icon_id.to_le_bytes());
    }
    (icons, group)
}

fn parse_ver_quad(version: &str) -> (u16, u16, u16, u16) {
    let core = version.split(['-', '+']).next().unwrap_or("0.3.0");
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch, 0)
}

fn push_utf16z(out: &mut Vec<u8>, text: &str) {
    for code in text.encode_utf16() {
        out.extend_from_slice(&code.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
}

fn pad4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn build_ver_block(
    key: &str,
    value_type: u16,
    value_len_units: u16,
    value: &[u8],
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&value_len_units.to_le_bytes());
    buf.extend_from_slice(&value_type.to_le_bytes());
    push_utf16z(&mut buf, key);
    pad4(&mut buf);
    buf.extend_from_slice(value);
    for child in children {
        pad4(&mut buf);
        buf.extend_from_slice(child);
    }
    let total_len = buf.len() as u16;
    buf[0..2].copy_from_slice(&total_len.to_le_bytes());
    buf
}

fn build_string_entry(key: &str, value: &str) -> Vec<u8> {
    let mut val_bytes = Vec::new();
    push_utf16z(&mut val_bytes, value);
    let word_count = (val_bytes.len() / 2) as u16;
    build_ver_block(key, 1, word_count, &val_bytes, &[])
}

fn build_version_info(version: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_ver_quad(version);
    let ver_ms = ((maj as u32) << 16) | (min as u32);
    let ver_ls = ((pat as u32) << 16) | (bld as u32);
    let ver_str = format!("{maj}.{min}.{pat}.{bld}");

    let mut fixed = Vec::with_capacity(52);
    for word in [
        0xFEEF_04BDu32,
        0x0001_0000,
        ver_ms,
        ver_ls,
        ver_ms,
        ver_ls,
        0x0000_003F,
        0x0000_0000,
        0x0004_0004,
        0x0000_0001,
        0x0000_0000,
        0x0000_0000,
        0x0000_0000,
    ] {
        fixed.extend_from_slice(&word.to_le_bytes());
    }

    let entries = vec![
        build_string_entry("CompanyName", "moeyui1"),
        build_string_entry("FileDescription", "Wireless Battery Monitor"),
        build_string_entry("FileVersion", &ver_str),
        build_string_entry("InternalName", "wireless-battery-monitor"),
        build_string_entry("LegalCopyright", "MIT License"),
        build_string_entry("OriginalFilename", "wireless-battery-monitor.exe"),
        build_string_entry("ProductName", "Wireless Battery Monitor"),
        build_string_entry("ProductVersion", &ver_str),
    ];
    let string_table = build_ver_block("040904b0", 1, 0, &[], &entries);
    let string_file_info = build_ver_block("StringFileInfo", 1, 0, &[], &[string_table]);

    let translation = build_ver_block("Translation", 0, 4, &[0x09, 0x04, 0xB0, 0x04], &[]);
    let var_file_info = build_ver_block("VarFileInfo", 1, 0, &[], &[translation]);

    build_ver_block(
        "VS_VERSION_INFO",
        0,
        fixed.len() as u16,
        &fixed,
        &[string_file_info, var_file_info],
    )
}

fn build_rsrc_coff(types: &[ResourceGroup], machine: u16, reloc_type: u16) -> Vec<u8> {
    let total_items: usize = types.iter().map(|(_, items)| items.len()).sum();
    let l1_size = 16 + types.len() * 8;
    let l2_size: usize = types.iter().map(|(_, items)| 16 + items.len() * 8).sum();
    let l3_size = total_items * (16 + 8);
    let data_entries_offset = l1_size + l2_size + l3_size;
    let data_blobs_offset = data_entries_offset + total_items * 16;

    let mut rsrc = Vec::new();
    let write_dir_hdr = |buf: &mut Vec<u8>, id_count: usize| {
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&(id_count as u16).to_le_bytes());
    };

    write_dir_hdr(&mut rsrc, types.len());
    let mut l2_cursor = l1_size;
    for (ty_id, items) in types {
        rsrc.extend_from_slice(&(*ty_id as u32).to_le_bytes());
        rsrc.extend_from_slice(&(0x8000_0000u32 | l2_cursor as u32).to_le_bytes());
        l2_cursor += 16 + items.len() * 8;
    }

    let mut l3_cursor = l1_size + l2_size;
    for (_, items) in types {
        write_dir_hdr(&mut rsrc, items.len());
        for (res_id, _) in items {
            rsrc.extend_from_slice(&(*res_id as u32).to_le_bytes());
            rsrc.extend_from_slice(&(0x8000_0000u32 | l3_cursor as u32).to_le_bytes());
            l3_cursor += 16 + 8;
        }
    }

    let mut entry_cursor = data_entries_offset;
    for (_, items) in types {
        for _ in items {
            write_dir_hdr(&mut rsrc, 1);
            rsrc.extend_from_slice(&0x0409u32.to_le_bytes());
            rsrc.extend_from_slice(&(entry_cursor as u32).to_le_bytes());
            entry_cursor += 16;
        }
    }

    let mut reloc_offsets = Vec::with_capacity(total_items);
    let mut blob_cursor = data_blobs_offset;
    for (_, items) in types {
        for (_, blob) in items {
            reloc_offsets.push(rsrc.len() as u32);
            rsrc.extend_from_slice(&(blob_cursor as u32).to_le_bytes());
            rsrc.extend_from_slice(&(blob.len() as u32).to_le_bytes());
            rsrc.extend_from_slice(&0u32.to_le_bytes());
            rsrc.extend_from_slice(&0u32.to_le_bytes());
            blob_cursor += (blob.len() + 3) & !3;
        }
    }

    for (_, items) in types {
        for (_, blob) in items {
            rsrc.extend_from_slice(blob);
            pad4(&mut rsrc);
        }
    }

    let raw_ptr = 60u32;
    let reloc_ptr = raw_ptr + rsrc.len() as u32;
    let sym_ptr = reloc_ptr + (reloc_offsets.len() * 10) as u32;

    let mut coff = Vec::with_capacity(sym_ptr as usize + 22);
    coff.extend_from_slice(&machine.to_le_bytes());
    coff.extend_from_slice(&1u16.to_le_bytes());
    coff.extend_from_slice(&0u32.to_le_bytes());
    coff.extend_from_slice(&sym_ptr.to_le_bytes());
    coff.extend_from_slice(&1u32.to_le_bytes());
    coff.extend_from_slice(&0u16.to_le_bytes());
    coff.extend_from_slice(&0u16.to_le_bytes());

    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes());
    coff.extend_from_slice(&0u32.to_le_bytes());
    coff.extend_from_slice(&(rsrc.len() as u32).to_le_bytes());
    coff.extend_from_slice(&raw_ptr.to_le_bytes());
    coff.extend_from_slice(&reloc_ptr.to_le_bytes());
    coff.extend_from_slice(&0u32.to_le_bytes());
    coff.extend_from_slice(&(reloc_offsets.len() as u16).to_le_bytes());
    coff.extend_from_slice(&0u16.to_le_bytes());
    coff.extend_from_slice(&0x4000_0040u32.to_le_bytes());

    coff.extend_from_slice(&rsrc);

    for va in reloc_offsets {
        coff.extend_from_slice(&va.to_le_bytes());
        coff.extend_from_slice(&0u32.to_le_bytes());
        coff.extend_from_slice(&reloc_type.to_le_bytes());
    }

    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes());
    coff.extend_from_slice(&1i16.to_le_bytes());
    coff.extend_from_slice(&0u16.to_le_bytes());
    coff.push(3u8);
    coff.push(0u8);

    coff.extend_from_slice(&4u32.to_le_bytes());
    coff
}
