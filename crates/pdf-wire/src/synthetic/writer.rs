//! Assembles a PDF file from numbered objects: the header, each object, the
//! cross-reference table giving every object's byte offset, and the trailer.

use super::crypt::Security;

pub(super) enum Object {
    /// An object written as it is, a dictionary for example.
    Dict(String),
    /// A stream: extra dictionary entries (the length is added) and its data.
    Stream { entries: String, data: Vec<u8> },
}

/// A file being assembled. Object numbers count from 1 in the order they
/// are reserved.
#[derive(Default)]
pub(super) struct Doc {
    objects: Vec<Option<Object>>,
}

impl Doc {
    /// Takes the next object number, for an object that must name another
    /// one before that one exists.
    pub(super) fn reserve(&mut self) -> u32 {
        self.objects.push(None);
        u32::try_from(self.objects.len()).expect("a synthetic file has few objects")
    }

    /// Fills a reserved number.
    pub(super) fn put(&mut self, number: u32, object: Object) {
        self.objects[number as usize - 1] = Some(object);
    }

    /// Adds an object under the next number.
    pub(super) fn add(&mut self, object: Object) -> u32 {
        let number = self.reserve();
        self.put(number, object);
        number
    }

    /// The finished file with `root` as its catalog.
    pub(super) fn finish(self, root: u32) -> Vec<u8> {
        self.write(root, None)
    }

    /// The finished file with every stream encrypted under `security`.
    pub(super) fn finish_encrypted(mut self, root: u32, security: &Security) -> Vec<u8> {
        let dictionary = self.add(Object::Dict(security.dictionary()));
        self.write(root, Some((dictionary, security)))
    }

    fn write(self, root: u32, security: Option<(u32, &Security)>) -> Vec<u8> {
        // The second line's bytes above 127 tell tools the file is binary.
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::with_capacity(self.objects.len());
        for (number, object) in (1..).zip(self.objects) {
            offsets.push(out.len());
            out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
            match object.expect("every reserved object is filled") {
                Object::Dict(body) => out.extend_from_slice(body.as_bytes()),
                Object::Stream { entries, data } => {
                    let data = match security {
                        Some((_, security)) => security.encrypt(number, &data),
                        None => data,
                    };
                    let length = data.len();
                    out.extend_from_slice(
                        format!("<< /Length {length}{entries} >>\nstream\n").as_bytes(),
                    );
                    out.extend_from_slice(&data);
                    out.extend_from_slice(b"\nendstream");
                }
            }
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let size = offsets.len() + 1;
        // Each entry is exactly 20 bytes, its line end included.
        out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        let encryption = security
            .map(|(number, security)| format!(" /Encrypt {number} 0 R {}", security.id_entry()))
            .unwrap_or_default();
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {size} /Root {root} 0 R{encryption} >>\nstartxref\n{xref}\n%%EOF\n"
            )
            .as_bytes(),
        );
        out
    }
}
