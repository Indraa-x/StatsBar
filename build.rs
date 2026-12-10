use std::{env, fs, path::PathBuf};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="StatsBar" version="2.8.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
  </windowsSettings></application>
</assembly>
"#;
const LOGO: &[u8] = include_bytes!("assets/statsbar-logo.png");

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

    // GRPICONDIR with a single PNG image, referenced by RT_ICON resource ID 1.
    let icon_width = u32::from_be_bytes(LOGO[16..20].try_into().unwrap());
    let icon_height = u32::from_be_bytes(LOGO[20..24].try_into().unwrap());
    assert!((1..=256).contains(&icon_width) && (1..=256).contains(&icon_height));
    let mut icon_group = [0; 20];
    u16_at(&mut icon_group, 2, 1);
    u16_at(&mut icon_group, 4, 1);
    icon_group[6] = icon_width as u8;
    icon_group[7] = icon_height as u8;
    u16_at(&mut icon_group, 10, 1);
    u16_at(&mut icon_group, 12, 32);
    u32_at(&mut icon_group, 14, LOGO.len() as u32);
    u16_at(&mut icon_group, 18, 1);

    // Resource types must be sorted by ID. Each type has one name and language.
    let resources: [(u32, &[u8]); 3] = [(3, LOGO), (14, &icon_group), (24, MANIFEST.as_bytes())];
    const SECTION_START: usize = 60;
    const DIRECTORY: u32 = 0x80000000;
    let root_size = 16 + resources.len() * 8;
    let data_entries = root_size + resources.len() * 48;
    let payload_start = data_entries + resources.len() * 16;
    let raw_size = payload_start + resources.iter().map(|(_, data)| data.len().next_multiple_of(4)).sum::<usize>();
    let reloc = SECTION_START + raw_size;
    let symbols = reloc + resources.len() * 10;
    let mut object = vec![0; symbols + 36 + 4];
    u16_at(&mut object, 0, 0x8664);
    u16_at(&mut object, 2, 1);
    u32_at(&mut object, 8, symbols as u32);
    u32_at(&mut object, 12, 2);
    object[20..25].copy_from_slice(b".rsrc");
    u32_at(&mut object, 36, raw_size as u32);
    u32_at(&mut object, 40, SECTION_START as u32);
    u32_at(&mut object, 44, reloc as u32);
    u16_at(&mut object, 52, resources.len() as u16);
    u32_at(&mut object, 56, 0x40300040);

    u16_at(&mut object, SECTION_START + 14, resources.len() as u16);
    let mut payload_offset = payload_start;
    for (index, (resource_type, data)) in resources.into_iter().enumerate() {
        let root_entry = 16 + index * 8;
        let name_directory = root_size + index * 48;
        let language_directory = name_directory + 24;
        let data_entry = data_entries + index * 16;
        let resource = &mut object[SECTION_START..reloc];
        u32_at(resource, root_entry, resource_type);
        u32_at(resource, root_entry + 4, DIRECTORY | name_directory as u32);
        u16_at(resource, name_directory + 14, 1);
        u32_at(resource, name_directory + 16, 1);
        u32_at(resource, name_directory + 20, DIRECTORY | language_directory as u32);
        u16_at(resource, language_directory + 14, 1);
        u32_at(resource, language_directory + 20, data_entry as u32);
        u32_at(resource, data_entry, payload_offset as u32);
        u32_at(resource, data_entry + 4, data.len() as u32);
        resource[payload_offset..payload_offset + data.len()].copy_from_slice(data);
        payload_offset += data.len().next_multiple_of(4);

        // ADDR32NB relocates each payload address relative to the mapped image.
        let relocation = reloc + index * 10;
        u32_at(&mut object, relocation, data_entry as u32);
        u16_at(&mut object, relocation + 8, 3);
    }
    object[symbols..symbols + 5].copy_from_slice(b".rsrc");
    u16_at(&mut object, symbols + 12, 1);
    object[symbols + 16] = 3;
    object[symbols + 17] = 1;
    u32_at(&mut object, symbols + 18, raw_size as u32);
    u16_at(&mut object, symbols + 22, resources.len() as u16);
    u32_at(&mut object, symbols + 36, 4);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("resources.obj");
    fs::write(&path, object).expect("write Windows resource object");
    println!("cargo:rustc-link-arg={}", path.display());
}
