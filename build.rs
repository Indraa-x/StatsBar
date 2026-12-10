use std::{env, fs, path::PathBuf};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="StatsBar" version="2.7.1.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
</assembly>
"#;

fn u16_at(buffer: &mut [u8], offset: usize, value: u16) {
    buffer[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn u32_at(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn main() {
    if env::var("TARGET").as_deref().map_or(true, |target| {
        !target.starts_with("x86_64-") || !target.contains("-windows-")
    }) { return; }

    // COFF resource directory: RT_MANIFEST, executable ID 1, language neutral.
    // ADDR32NB makes the resource-data pointer relative to the mapped PE image.
    const SECTION_START: usize = 60;
    const DATA_ENTRY: usize = 72;
    const TEXT_START: usize = 88;
    let raw_size = (TEXT_START + MANIFEST.len()).next_multiple_of(4);
    let reloc = SECTION_START + raw_size;
    let symbols = reloc + 10;
    let mut object = vec![0; symbols + 36 + 4];
    u16_at(&mut object, 0, 0x8664);
    u16_at(&mut object, 2, 1);
    u32_at(&mut object, 8, symbols as u32);
    u32_at(&mut object, 12, 2);
    object[20..25].copy_from_slice(b".rsrc");
    u32_at(&mut object, 36, raw_size as u32);
    u32_at(&mut object, 40, SECTION_START as u32);
    u32_at(&mut object, 44, reloc as u32);
    u16_at(&mut object, 52, 1);
    u32_at(&mut object, 56, 0x40300040);

    let resource = &mut object[SECTION_START..reloc];
    for (level, id) in [(0, 24), (1, 1), (2, 0)] {
        let offset = 24 * level;
        u16_at(resource, offset + 14, 1);
        u32_at(resource, offset + 16, id);
        let next = if level == 2 { DATA_ENTRY as u32 } else { 0x80000000 | (offset + 24) as u32 };
        u32_at(resource, offset + 20, next);
    }
    u32_at(resource, DATA_ENTRY, TEXT_START as u32);
    u32_at(resource, DATA_ENTRY + 4, MANIFEST.len() as u32);
    resource[TEXT_START..TEXT_START + MANIFEST.len()].copy_from_slice(MANIFEST.as_bytes());
    u32_at(&mut object, reloc, DATA_ENTRY as u32);
    u16_at(&mut object, reloc + 8, 3);
    object[symbols..symbols + 5].copy_from_slice(b".rsrc");
    u16_at(&mut object, symbols + 12, 1);
    object[symbols + 16] = 3;
    object[symbols + 17] = 1;
    u32_at(&mut object, symbols + 18, raw_size as u32);
    u16_at(&mut object, symbols + 22, 1);
    u32_at(&mut object, symbols + 36, 4);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("manifest.obj");
    fs::write(&path, object).expect("write Windows manifest object");
    println!("cargo:rustc-link-arg={}", path.display());
}
