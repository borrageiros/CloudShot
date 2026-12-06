//! Writes the Windows resources of `cloudshot.exe` (icon and version
//! information) as a `.res` file, which MSVC's `link.exe` accepts as an
//! input. Pure Rust, so building needs no resource compiler (`rc.exe`).
//!
//! Formats: "Resource File Formats", `GRPICONDIR` and `VS_VERSIONINFO` in
//! the Win32 documentation.

/// Resource types.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// en-US, the language of the version strings.
const LANG: u16 = 0x0409;

/// Text shown in Explorer's Properties → Details and Task Manager.
pub(crate) struct VersionInfo<'a> {
    pub(crate) version: [u16; 4],
    pub(crate) product: &'a str,
    pub(crate) description: &'a str,
    pub(crate) company: &'a str,
    pub(crate) copyright: &'a str,
    pub(crate) file_name: &'a str,
}

/// The `.res` bytes for the icons of `ico` (an `.ico` file) and `info`.
pub(crate) fn build(ico: &[u8], info: &VersionInfo<'_>) -> Result<Vec<u8>, String> {
    let images = parse_ico(ico)?;
    let mut res = Vec::new();
    // A .res file starts with an empty entry.
    entry(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    push16(&mut group, 0);
    push16(&mut group, 1);
    push16(
        &mut group,
        u16::try_from(images.len()).map_err(|e| e.to_string())?,
    );
    for (i, image) in images.iter().enumerate() {
        let id = u16::try_from(i + 1).map_err(|e| e.to_string())?;
        entry(&mut res, RT_ICON, id, 0x1010, image.data);
        // GRPICONDIRENTRY: the ICONDIRENTRY with the image offset replaced
        // by its resource id.
        group.extend_from_slice(&image.header[..12]);
        push16(&mut group, id);
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    entry(&mut res, RT_VERSION, 1, 0x0030, &version_info(info));
    Ok(res)
}

struct IcoImage<'a> {
    /// The 16-byte ICONDIRENTRY.
    header: &'a [u8],
    data: &'a [u8],
}

fn parse_ico(ico: &[u8]) -> Result<Vec<IcoImage<'_>>, String> {
    let count = usize::from(read16(ico, 4)?);
    (0..count)
        .map(|i| {
            let header = ico
                .get(6 + 16 * i..22 + 16 * i)
                .ok_or("truncated icon directory")?;
            let size = read32(header, 8)? as usize;
            let offset = read32(header, 12)? as usize;
            let data = ico
                .get(offset..offset + size)
                .ok_or("icon image out of bounds")?;
            Ok(IcoImage { header, data })
        })
        .collect()
}

/// One resource entry with numeric type and name.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let mut header = Vec::new();
    push32(&mut header, data.len() as u32);
    push32(&mut header, 32);
    for ordinal in [kind, name] {
        push16(&mut header, 0xFFFF);
        push16(&mut header, ordinal);
    }
    push32(&mut header, 0); // DataVersion
    push16(&mut header, flags);
    push16(&mut header, if kind == 0 { 0 } else { LANG });
    push32(&mut header, 0); // Version
    push32(&mut header, 0); // Characteristics
    res.extend_from_slice(&header);
    res.extend_from_slice(data);
    align(res);
}

fn version_info(info: &VersionInfo<'_>) -> Vec<u8> {
    let [a, b, c, d] = info.version.map(u32::from);
    let version_ms = (a << 16) | b;
    let version_ls = (c << 16) | d;
    let mut fixed = Vec::new();
    for value in [
        0xFEEF_04BD, // signature
        0x0001_0000, // structure version
        version_ms,
        version_ls,
        version_ms,
        version_ls,
        0x3F,        // file flags mask
        0,           // file flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0,
        0,
    ] {
        push32(&mut fixed, value);
    }

    let version = format!("{a}.{b}.{c}");
    let strings: Vec<u8> = [
        ("CompanyName", info.company),
        ("FileDescription", info.description),
        ("FileVersion", version.as_str()),
        ("InternalName", info.product),
        ("LegalCopyright", info.copyright),
        ("OriginalFilename", info.file_name),
        ("ProductName", info.product),
        ("ProductVersion", version.as_str()),
    ]
    .iter()
    .flat_map(|(key, value)| {
        let mut text = utf16(value);
        text.extend_from_slice(&[0, 0]);
        node(
            key,
            (value.encode_utf16().count() + 1) as u16,
            1,
            &text,
            &[],
        )
    })
    .collect();
    let table = node("040904B0", 0, 1, &[], &strings);
    let string_info = node("StringFileInfo", 0, 1, &[], &table);
    let mut translation = Vec::new();
    push16(&mut translation, LANG);
    push16(&mut translation, 1200); // Unicode
    let var = node("Translation", 4, 0, &translation, &[]);
    let var_info = node("VarFileInfo", 0, 1, &[], &var);
    let mut children = string_info;
    children.extend_from_slice(&var_info);
    node("VS_VERSION_INFO", fixed.len() as u16, 0, &fixed, &children)
}

/// A version-info block: length, value length, type, key, value, children,
/// each part aligned to 32 bits.
fn node(key: &str, value_length: u16, kind: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0];
    push16(&mut out, value_length);
    push16(&mut out, kind);
    out.extend_from_slice(&utf16(key));
    out.extend_from_slice(&[0, 0]);
    align(&mut out);
    out.extend_from_slice(value);
    if !children.is_empty() {
        align(&mut out);
        out.extend_from_slice(children);
    }
    let length = out.len() as u16;
    out[..2].copy_from_slice(&length.to_le_bytes());
    align(&mut out);
    out
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn align(bytes: &mut Vec<u8>) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
}

fn push16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn read16(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .and_then(|b| b.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| "truncated icon file".to_string())
}

fn read32(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| "truncated icon file".to_string())
}
