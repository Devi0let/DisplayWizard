use windows::core::PCWSTR;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};

const BLOCK_SIZE: usize = 128;
const MAX_EDID_SIZE: usize = BLOCK_SIZE * 256;
const EDID_HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];

/// Windows can keep the display descriptor even when its display path is inactive.
pub(super) fn hdr_support(id: &str) -> Option<bool> {
    let (model, instance) = super::id_parts(id)?;
    let key =
        format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{instance}\Device Parameters");
    let edid = binary_value(&key, "EDID").unwrap_or_default();
    let override_key = format!(r"{key}\EDID_OVERRIDE");
    supports_hdr(&edid, |index| {
        binary_value(&override_key, &index.to_string())
    })
}

fn binary_value(key: &str, name: &str) -> Option<Vec<u8>> {
    let key: Vec<u16> = key.encode_utf16().chain(std::iter::once(0)).collect();
    let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let read = |data, size: &mut u32| unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            data,
            Some(size),
        )
    };
    let mut size = 0;
    if read(None, &mut size).0 != 0 || size == 0 || size as usize > MAX_EDID_SIZE {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    if read(Some(data.as_mut_ptr().cast()), &mut size).0 != 0 {
        return None;
    }
    data.truncate(size as usize);
    Some(data)
}

fn supports_hdr(edid: &[u8], override_block: impl Fn(usize) -> Option<Vec<u8>>) -> Option<bool> {
    let block = |index: usize| {
        let replacement = override_block(index);
        let block: [u8; BLOCK_SIZE] = replacement
            .as_deref()
            .or_else(|| edid.get(index * BLOCK_SIZE..(index + 1) * BLOCK_SIZE))?
            .try_into()
            .ok()?;
        (block.iter().copied().fold(0u8, u8::wrapping_add) == 0).then_some(block)
    };
    let base = block(0)?;
    if !base.starts_with(&EDID_HEADER) {
        return None;
    }

    let mut supported = Some(false);
    for index in 1..=usize::from(base[126]) {
        match block(index).as_ref().and_then(extension_supports_hdr) {
            Some(true) => return Some(true),
            Some(false) => (),
            None => supported = None,
        }
    }
    supported
}

fn extension_supports_hdr(block: &[u8; BLOCK_SIZE]) -> Option<bool> {
    if block[0] == 0x70 && block[1] >= 0x20 {
        return displayid_supports_hdr(block);
    }
    if block[0] != 0x02 || block[1] < 3 || block[2] == 0 {
        return Some(false);
    }
    let mut blocks = block[..127].get(4..usize::from(block[2]))?;
    while let Some((&header, rest)) = blocks.split_first() {
        let size = usize::from(header & 0x1f);
        let payload = rest.get(..size)?;
        // CTA-861 HDR Static Metadata, with the PQ (SMPTE ST 2084) transfer function.
        if header >> 5 == 7 && payload.first() == Some(&0x06) {
            let [_, eotf, _, ..] = payload else {
                return None;
            };
            if eotf & 0x04 != 0 {
                return Some(true);
            }
        }
        blocks = &rest[size..];
    }
    Some(false)
}

fn displayid_supports_hdr(block: &[u8; BLOCK_SIZE]) -> Option<bool> {
    let end = 5 + usize::from(block[2]);
    let mut blocks = block[..126].get(5..end)?;
    while !blocks.is_empty() {
        let [tag, _, size, rest @ ..] = blocks else {
            return None;
        };
        let payload = rest.get(..usize::from(*size))?;
        if *tag == 0x26 {
            // Display Interface Features can list PQ as a standard or additional EOTF.
            let standard_pq = payload.get(6)? & (1 << 6) != 0;
            let additional = payload.get(9..9 + usize::from(*payload.get(8)?))?;
            if standard_pq || additional.iter().any(|value| value & 0x0f == 8) {
                return Some(true);
            }
        }
        blocks = &rest[usize::from(*size)..];
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checksum(mut block: [u8; BLOCK_SIZE]) -> [u8; BLOCK_SIZE] {
        block[127] = 0u8.wrapping_sub(block[..127].iter().copied().fold(0, u8::wrapping_add));
        block
    }

    #[test]
    fn distinguishes_hdr_sdr_and_incomplete_cached_descriptors() {
        let mut base = [0; BLOCK_SIZE];
        base[..8].copy_from_slice(&EDID_HEADER);
        base[126] = 1;
        let base = checksum(base);
        let mut extension = [0; BLOCK_SIZE];
        extension[..8].copy_from_slice(&[2, 3, 8, 0, 0xe3, 6, 0x05, 1]);
        let hdr = checksum(extension);
        extension[6] = 0x01;
        let sdr = checksum(extension);
        let edid = [base, hdr].concat();
        assert_eq!(supports_hdr(&edid, |_| None), Some(true));
        assert_eq!(supports_hdr(&base, |_| None), None);
        assert_eq!(supports_hdr(&[base, extension].concat(), |_| None), None);
        assert_eq!(supports_hdr(&[base, sdr].concat(), |_| None), Some(false));
        assert_eq!(
            supports_hdr(&edid, |index| (index == 1).then(|| sdr.to_vec())),
            Some(false),
        );
    }

    #[test]
    fn reads_pq_from_displayid_interface_features() {
        let mut extension = [0; BLOCK_SIZE];
        extension[..17].copy_from_slice(&[
            0x70, 0x20, 12, 0, 0, 0x26, 0, 9, 0, 0, 0, 0, 0, 0, 0x40, 0, 0,
        ]);
        assert_eq!(extension_supports_hdr(&extension), Some(true));
        extension[14] = 0;
        assert_eq!(extension_supports_hdr(&extension), Some(false));
    }
}
